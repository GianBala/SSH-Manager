<script lang="ts">
  import { sentence } from '../domain/failure';
  import { label } from '../domain/host';
  import { tr, trIfKnown } from '../domain/i18n';
  import { activityText, byPerson, firewallText, isSilent, isTunnelOnly, isUnlisted, keyName, keyOf, limitsText, passwordsText, signInText, stateOf, stateText } from '../domain/this-computer';
  import { duration } from '../domain/time';
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';

  let { app }: { app: AppState } = $props();
  const computer = $derived(app.computer);
  const overview = $derived(computer.overview);
  const status = $derived(overview && stateOf(overview));
  const busy = $derived(computer.work !== null);
  const changing = $derived(computer.work === 'on' || computer.work === 'off');

  const reachedFrom = $derived(
    app.tunnels.reachedFrom.map((id) => {
      const host = app.hosts.find((h) => h.id === id);
      return host ? label(host.details) : tr('Um servidor excluído');
    }),
  );

  let now = $state(Date.now());
  $effect(() => {
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });
  $effect(() => app.computer.watch());
</script>

<div class="page">
  <div class="page-top"><h1>{tr('Este computador')}</h1></div>
  {#if reachedFrom.length}
    <p class="hint" id="reverse-tunnels" role="status">
      {reachedFrom.length === 1 ? tr('{0} alcança este computador por um túnel reverso', reachedFrom[0]!) : tr('{0} servidores alcançam este computador por túneis reversos', reachedFrom.length)}, {tr('sem passar pelo firewall nem pelas chaves desta tela.')}
      <button class="link" onclick={() => app.go('tunnels')}>{tr('Ver túneis')}</button>
    </p>
  {/if}

  {#if computer.error}
    <p class="hint" role="alert">{computer.error}</p>
  {:else if overview && status}
    <section class={['door', status]} id="door" aria-busy={changing}>
      <span class="lamp"></span>
      <div class="about">
        <h2>{tr(stateText[status].title)}</h2>
        <p>
          {#if changing && status === 'missing'}{tr('Depois da permissão, o sistema baixa e instala o servidor. Isso pode levar vários minutos. Já se passaram {0}.', duration(now - computer.workSince))}
          {:else if changing}{tr('Aguardando a permissão e o sistema concluir…')}
          {:else if overview.manageable}{tr(stateText[status].text)}
          {:else}{tr('Este sistema não usa o systemd, então o app só mostra a situação, sem ligar ou desligar.')}{/if}
        </p>
      </div>
      {#if overview.manageable}
        <div class="actions">
          {#if status === 'missing' || status === 'off'}
            <button class="btn primary" id="turn-on" disabled={busy} onclick={() => computer.turnOn()}>{status === 'missing' ? tr('Instalar e ligar') : tr('Ligar')}</button>
          {:else}
            {#if status === 'blocked' || status === 'partial'}<button class="btn primary" id="open-firewall" disabled={busy} onclick={() => computer.turnOn()}>{tr('Liberar na rede local')}</button>{/if}
            <button class="btn danger" id="turn-off" disabled={busy} onclick={() => computer.turnOff()}>{tr('Desligar')}</button>
          {/if}
        </div>
      {/if}
      {#if overview.installed}
        <dl>
          <div><dt>{tr('Liga com o computador')}</dt><dd>{overview.automatic ? tr('Sim') : tr('Não')}</dd></div>
          <div><dt>{tr('Porta')}</dt><dd>{overview.portsGuessed ? tr('{0}, se não foi trocada', overview.ports.join(', ')) : overview.ports.join(', ')}</dd></div>
          <div><dt>{tr('Firewall')}</dt><dd>{tr(firewallText[overview.firewall])}</dd></div>
          {#if overview.windows && overview.running && (overview.firewall === 'open' || overview.firewall === 'private')}
            {const open = $derived(overview.firewall === 'open')}
            <div>
              <dt>{tr('Redes públicas')}</dt>
              <dd>{open ? tr('Liberadas') : tr('Bloqueadas')} <button class="link" id="public-networks" disabled={busy} onclick={() => computer.allowPublic(!open)}>{open ? tr('Bloquear') : tr('Liberar')}</button></dd>
            </div>
          {/if}
        </dl>
        {#if overview.running && overview.firewall === 'off'}<p class="warning">{tr('Sem um firewall ligado, qualquer pessoa em uma rede a que este computador se conectar pode tentar entrar, inclusive em redes públicas.')}</p>{/if}
      {/if}
    </section>

    {#if overview.running && overview.entrances.length}
      <section id="entrances">
        <h2>{tr('Como entrar')}</h2>
        <ul>
          {#each overview.entrances as { network, ip, command } (`${network} ${ip}`)}
            <li>
              <div class="about"><small>{network}</small><code class="mono">{command}</code></div>
              <button class="btn" onclick={() => computer.copy(command)}>{tr('Copiar')}</button>
            </li>
          {/each}
        </ul>
        <p class="hint">
          {tr('Digite o comando da rede em que o outro aparelho também está. Pela internet, só com uma VPN.')}
          {#if overview.windows && overview.passwords !== false}{tr('A senha é a da sua conta do Windows, não o PIN.')}{/if}
        </p>
      </section>
    {/if}

    {#if overview.running || computer.incoming.length}
      <section id="incoming">
        <h2>{tr('Quem está conectado')}</h2>
        <ul>
          {#each byPerson(computer.incoming) as connections, i (`${connections[0].pid} ${connections[0].address} ${i}`)}
            {const connection = $derived(connections[0])}
            {const several = $derived(connections.length > 1)}
            {const key = $derived(keyOf(connection, overview.keys))}
            {const signIn = $derived(signInText(connection, overview.keys))}
            {const activity = $derived(activityText(connection, overview.keys))}
            <li>
              <Icon name="computer" />
              <div class="about">
                <b>{connection.user ? tr('{0}, de {1}', connection.user, connection.address) : connection.address}</b>
                <small>
                  {#if several}{tr('{0} conexões', connections.length)}
                  {:else if activity && connection.started}{activity} · {tr('Há {0}', duration(now - connection.started * 1000))}
                  {:else if connection.started}{tr('Há {0}', duration(now - connection.started * 1000))}
                  {:else if !connection.pid}{tr('Ainda não entrou')}{/if}
                </small>
                {#if signIn}<small class="sign-in">{signIn}</small>{/if}
                {#if connection.fingerprint}<code class="mono">{connection.fingerprint}</code>{/if}
              </div>
              {#if connection.pid}
                <div class="key-actions">
                  {#if key}<button class="btn" onclick={() => computer.copyKey(key)}>{tr('Copiar .pub')}</button>{/if}
                  <button class="btn danger" disabled={busy} onclick={() => computer.end(connections)}>{several ? tr('Encerrar todas') : tr('Encerrar')}</button>
                </div>
              {/if}
              {#if several}
                <ul class="each">
                  {#each connections as one (`${one.pid} ${one.started}`)}
                    {const time = $derived(duration(now - one.started * 1000))}
                    {const opened = $derived(activityText(one, overview.keys))}
                    <li>
                      <span>{opened ? `${opened} · ` : ''}{tr('Há {0}', time)}</span>
                      <button class="btn danger" aria-label={tr('Encerrar a conexão aberta há {0}', time)} disabled={busy} onclick={() => computer.end([one])}>{tr('Encerrar')}</button>
                    </li>
                  {/each}
                </ul>
              {/if}
            </li>
          {:else}
            <li class="none">{overview.portsGuessed ? tr('Ninguém na porta {0}. Se ela foi trocada, toque em Mostrar para conferir.', overview.ports.join(', ')) : tr('Ninguém no momento.')}</li>
          {/each}
        </ul>
        {#if computer.incoming.some((c) => isUnlisted(c, overview.keys))}<p class="hint">{tr('Uma chave fora da lista pode ter sido removida depois de a pessoa entrar, ou ser de outra conta deste computador.')}</p>{/if}
        {#if computer.incoming.some((c) => isSilent(c, overview.keys))}<p class="hint">{tr('Uma conexão sem atividade visível pode ser um túnel de outro programa ou estar parada.')}</p>{/if}
        {#if computer.incoming.some((c) => isTunnelOnly(c, overview.keys))}<p class="hint">{tr('Um túnel com chave só para túneis pode voltar sozinho depois de encerrado. Para impedir, desative a chave antes.')}</p>{/if}
      </section>
    {/if}

    <section id="authorized">
      <div class="heading">
        <h2>{tr('Chaves que podem entrar')}</h2>
        {#if !overview.keysError}<button class="btn" id="authorize" disabled={busy} onclick={() => computer.authorize()}><Icon name="plus" size={18} />{tr('Autorizar chave')}</button>{/if}
      </div>
      <ul>
        {#if overview.keysError}
          <li class="none">{sentence(overview.keysError)}</li>
        {:else if overview.keys}
          {#each overview.keys as key, i (`${i} ${key.line}`)}
            <li class={{ inactive: !key.active }}>
              <Icon name="key" />
              <div class="about">
                <b>{keyName(key)}{#if !key.active}<span class="tag">{tr('Desativada')}</span>{/if}</b>
                <small class="limits">{limitsText(key)}</small>
                <small>{trIfKnown(key.kind)}</small>
                <code class="mono">{key.fingerprint}</code>
              </div>
              <div class="key-actions">
                {#if key.limits}<button class="btn" disabled={busy} onclick={() => computer.editLimits(key)}>{tr('Editar limites')}</button>{/if}
                <button class="btn" disabled={busy} onclick={() => computer.setActive(key, !key.active)}>{key.active ? tr('Desativar') : tr('Reativar')}</button>
                <button class="btn danger" disabled={busy} onclick={() => computer.revoke(key)}>{tr('Remover')}</button>
              </div>
            </li>
          {:else}
            <li class="none">{tr('Nenhuma. No outro aparelho, copie a chave pública dele e cole aqui.')}</li>
          {/each}
        {:else}
          <li class="none">
            <span class="about">{tr('O Windows só mostra estas chaves a um administrador.')}</span>
            <button class="btn" id="inspect" disabled={busy} onclick={() => computer.inspect()}>{tr('Mostrar')}</button>
          </li>
        {/if}
      </ul>
      {#if overview.keys?.length}<p class="hint">{tr('Limitar ou desativar uma chave vale para as próximas conexões. As abertas continuam até serem encerradas, e quem entra com senha não é afetado.')}</p>{/if}
      {#if overview.otherKeys.length && !overview.keysError}<p class="hint" id="other-keys">{tr('O servidor também aceita chaves de outro lugar, que não aparecem nesta lista: {0}', overview.otherKeys.join(', '))}</p>{/if}
      {#if overview.keysProtected}<p class="hint">{tr('Sua conta é de administrador, e no Windows estas chaves valem para todas as contas de administrador.')}</p>{/if}
    </section>

    {#if overview.installed}
      <section id="passwords">
        <h2>{tr('O que é aceito para entrar')}</h2>
        <div class="segments">
          <button aria-pressed={overview.passwords === true} disabled={busy || !overview.manageable} onclick={() => computer.setPasswords(true)}>{tr('Chaves e senhas')}</button>
          <button aria-pressed={overview.passwords === false} disabled={busy || !overview.manageable} onclick={() => computer.setPasswords(false)}>{tr('Só chaves')}</button>
        </div>
        <p class="hint">
          {tr(passwordsText(overview))}
          {#if overview.passwords !== true && overview.passwordExceptions === null && overview.manageable}<button class="link" id="inspect-passwords" disabled={busy} onclick={() => computer.inspect()}>{tr('Mostrar')}</button>{/if}
        </p>
      </section>
    {/if}
  {:else}
    <p class="hint">{tr('Procurando…')}</p>
  {/if}
</div>

<style>
  .page { height: 100%; }
  section { margin-bottom: 28px; animation: rise 0.42s var(--ease) backwards; }
  section:nth-of-type(2) { animation-delay: 0.04s; }
  section:nth-of-type(3) { animation-delay: 0.08s; }
  section:nth-of-type(n + 4) { animation-delay: 0.12s; }
  h2 { margin-bottom: 8px; font-size: 15px; font-weight: 600; color: var(--dim); }

  .door { display: grid; grid-template-columns: auto 1fr auto; align-items: center; gap: 4px 16px; padding: 18px; border: 1px solid var(--line); border-radius: 16px; background: var(--panel); }
  .door h2 { margin: 0; font-size: 19px; line-height: 1.25; color: var(--ink); }
  .door p { max-width: 62ch; color: var(--dim); }
  .lamp { width: 14px; height: 14px; border: 2px solid var(--dim); border-radius: 50%; transition: background-color 0.3s, box-shadow 0.3s; }
  .on .lamp { border-color: var(--live); background: var(--live); box-shadow: 0 0 0 5px color-mix(in srgb, var(--live) 22%, transparent); }
  /* Além da cor, a forma muda: quadrado é problema. */
  .blocked .lamp, .partial .lamp, .public .lamp { border-color: var(--bad); border-radius: 3px; background: var(--bad); }
  .door[aria-busy='true'] .lamp { border-color: var(--focus); border-right-color: transparent; border-radius: 50%; background: none; box-shadow: none; animation: spin 0.7s linear infinite; }
  .actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }
  dl { display: flex; flex-wrap: wrap; grid-column: 1 / -1; gap: 10px 36px; margin: 14px 0 0; padding-top: 14px; border-top: 1px solid var(--line); }
  dt { font-size: 14px; color: var(--dim); }
  dd { margin: 0; font-weight: 600; }
  .link { font-size: 14px; font-weight: 600; text-decoration: underline; text-underline-offset: 3px; }
  .door .warning { grid-column: 1 / -1; margin-top: 10px; color: var(--ink); }

  .heading { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-bottom: 8px; }
  .heading h2 { flex: 1 0 auto; margin: 0; }
  ul { overflow: hidden; border: 1px solid var(--line); border-radius: 14px; background: var(--panel); }
  li { display: flex; align-items: center; gap: 14px; padding: 10px 14px; }
  li + li { border-top: 1px solid var(--line); }
  .about { flex: 1; min-width: 0; }
  .about code { display: block; }
  b { display: block; overflow: hidden; font-weight: 600; text-overflow: ellipsis; white-space: nowrap; }
  small { display: block; font-size: 14px; color: var(--dim); }
  .limits, .sign-in { overflow-wrap: anywhere; color: var(--ink); }
  .key-actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }
  li:has(.each) { flex-wrap: wrap; }
  .each { flex: 1 0 100%; border-width: 1px 0 0; border-radius: 0; }
  .each li { justify-content: space-between; padding: 8px 0 8px 34px; font-size: 14px; }
  .inactive :is(b, .limits, code), .inactive > :global(svg) { opacity: 0.55; }
  .tag { margin-left: 8px; padding: 1px 8px; border: 1px solid var(--dim); border-radius: 99px; font-size: 13px; font-weight: 500; }
  .none { padding: 16px; color: var(--dim); }
  .hint { max-width: 74ch; margin-top: 8px; }
  #reverse-tunnels { margin: 0 0 16px; }
  .segments { width: fit-content; max-width: 100%; flex-wrap: wrap; }
  .segments button:disabled { cursor: default; opacity: 0.6; }
  @media (max-width: 640px) {
    .door { grid-template-columns: auto 1fr; }
    .actions { grid-column: 1 / -1; justify-content: flex-start; margin-top: 10px; }
    li:has(.key-actions) { flex-wrap: wrap; }
    .key-actions { width: 100%; justify-content: flex-start; }
  }
</style>
