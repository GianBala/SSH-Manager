<script lang="ts">
  import { tr } from '../domain/i18n';
  import { onMount, untrack } from 'svelte';
  import { createAcknowledger } from '../application/acknowledger';
  import { createReconnection } from '../application/reconnection';
  import type { TerminalSession } from '../application/gateways';
  import { createWriteQueue } from '../application/write-queue';
  import { asFailure, describe } from '../domain/failure';
  import { excerpt } from '../domain/paste';
  import type { SessionEnd } from '../domain/session';
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import type { Session } from './session.svelte';
  import StatusDot from './StatusDot.svelte';
  import { TerminalScreen } from './terminal';
  import TerminalSearch from './TerminalSearch.svelte';

  let {
    app,
    session: given,
    focused,
    visible,
    shared,
  }: {
    app: AppState;
    session: Session;
    /** É a sessão que recebe o teclado. */
    focused: boolean;
    visible: boolean;
    /** Divide a aba com outras sessões. */
    shared: boolean;
  } = $props();

  /** Nunca muda: cada sessão tem o próprio painel. Fixá-la permite usá-la até no desmonte. */
  const session = untrack(() => given);
  /** Quem digitou `exit` há pouco quer fechar; qualquer outro fim fica na tela, explicado. */
  const JUST_TYPED = 4000;

  let container: HTMLDivElement;
  let ready = $state(false);
  let exitCode = $state<number | null>(null);
  let results = $state.raw({ at: -1, count: 0 });
  let connection: TerminalSession | null = null;
  let typedAt = 0;
  let disposed = false;
  /** Distingue as conexões: a que chega depois de o usuário parar, ou de outra começar, é descartada. */
  let run = 0;
  let now = $state(Date.now());

  /** Função, e não `$derived`, porque o terminal ainda a consulta enquanto é desmontado. */
  const over = () => ['ended', 'lost', 'failed'].includes(session.phase);
  const write = createWriteQueue(async (data) => connection?.write(data));

  const screen = new TerminalScreen(
    untrack(() => app.settings),
    {
      data(data) {
        // Ao ser desmontado, o terminal ainda avisa que perdeu o foco.
        if (disposed) return;
        if (over() && data === '\r') return void open();
        if (session.phase === 'reconnecting') {
          if (data === '\r') reconnection.hurry();
          return;
        }
        typedAt = Date.now();
        void write(data);
      },
      paste: (text) => void app.pasteText(session, text),
      resize: (size) => void connection?.resize(size).catch(() => {}),
      openLink: (url) => void app.report(() => app.gateways.system.openLink(url)),
      copy(text) {
        // Uma sessão que ninguém está vendo não troca o que o usuário copiou.
        if (!visible) return;
        void app.report(async () => {
          await app.gateways.system.copy(text);
          app.notify(tr('{0} copiou para a área de transferência: {1}', session.title, excerpt(text)));
        });
      },
      results: (at, count) => (results = { at, count }),
    },
  );
  untrack(() => {
    session.screen = screen;
    session.reconnect = () => (session.phase === 'reconnecting' ? reconnection.hurry() : void open());
    session.send = (data) => {
      typedAt = Date.now();
      void write(data);
    };
  });

  $effect(() => screen.apply(app.settings));
  $effect(() => {
    // Uma janela aberta tem prioridade sobre o terminal; ao fechar, ela devolve o foco.
    if (ready && visible && focused && !session.searching && app.dialogs.length === 0 && !app.palette) screen.focus();
  });

  /** Algo que o shell escreveu mostra que ele está pronto; alguns servidores não escrevem nada. */
  let greeted = () => {};
  const greeting = () =>
    new Promise<void>((resolve) => {
      greeted = () => setTimeout(resolve, 150);
      setTimeout(resolve, 2000);
    });

  const reconnection = createReconnection(retry, {
    waiting: (at) => {
      now = Date.now();
      session.retryAt = at;
    },
    trying: () => (session.retryAt = null),
    gaveUp: () => session.become('lost'),
  });
  $effect(() => {
    if (session.retryAt === null || session.phase !== 'reconnecting') return;
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });

  /** `quiet` refaz uma sessão que caiu, sem perguntar nada. */
  function connect(mine: number, quiet = false) {
    let opened: TerminalSession | null = null;
    /** O que o programa interrompido deixou na tela só sai quando há algo novo para mostrar. */
    let recovered: Promise<void> | null = null;
    // A saída pode chegar antes de a sessão ser devolvida; as confirmações esperam por ela.
    let early = 0;
    const acknowledge = createAcknowledger((bytes) => {
      if (opened) opened.acknowledge(bytes);
      else early += bytes;
    });
    const output = {
      data(bytes: Uint8Array) {
        if (mine !== run) return;
        greeted();
        const draw = () => screen.write(bytes, () => acknowledge(bytes.length));
        if (!quiet) return draw();
        recovered ??= screen.recover();
        void recovered.then(draw);
      },
      refused: () => mine === run && (session.refused = true),
      ended: (end: SessionEnd) => mine === run && finished(end),
    };
    const { connections } = app.gateways;
    const open = quiet ? connections.reopenTerminal : connections.openTerminal;
    const opening = session.host
      ? open(session.host.id, screen.size, output)
      : connections.openLocalTerminal(screen.size, output);
    return opening.then((result) => {
      opened = result;
      if (early > 0) opened.acknowledge(early);
      return opened;
    });
  }

  function finished({ exitCode: code, lost }: SessionEnd) {
    const lasted = session.phase === 'open' ? Date.now() - session.since : 0;
    // Abrir de novo com um acesso sem terminal poderia repetir o comando único da chave.
    const restores = lost && session.host !== null && !session.refused;
    run++;
    connection = null;
    session.remoteId = null;
    exitCode = code;
    if (restores) {
      session.become('reconnecting');
      return void reconnection.start(lasted);
    }
    session.become(lost ? 'lost' : 'ended');
    if (code !== null && Date.now() - typedAt < JUST_TYPED) app.closeSession(session);
  }

  function begin() {
    session.refused = false;
    session.error = null;
    return ++run;
  }

  /** A conexão ficou pronta. O shell pode já ter terminado, ou o usuário, desistido. */
  function opened(terminal: TerminalSession, mine: number, prompt: Promise<void>, automatic = false) {
    if (disposed || mine !== run) return void terminal.close();
    connection = terminal;
    session.remoteId = terminal.id;
    // O tamanho pode ter mudado enquanto a conexão abria.
    void terminal.resize(screen.size).catch(() => {});
    session.become('open');
    void session.panes?.right.refresh();
    void prompt.then(() => {
      if (mine === run && session.takesCommands) void app.snippets.connected(session, automatic);
    });
  }

  async function open() {
    const again = over();
    reconnection.stop();
    session.become('connecting');
    const mine = begin();
    const prompt = greeting();
    if (again) {
      void screen.recover();
      keepTyping();
    }
    try {
      const terminal = session.host
        ? await app.connecting(session.host, () => connect(mine), (waiting) => session.become(waiting ? 'confirming' : 'connecting'))
        : await connect(mine);
      opened(terminal, mine, prompt);
    } catch (cause) {
      if (disposed) return;
      const failure = asFailure(cause);
      if (failure.code === 'cancelled') return again ? session.become('lost') : app.closeSession(session);
      session.error = describe(failure);
      session.become('failed');
    }
  }

  /** Uma tentativa de refazer a sessão que caiu. Devolve se vale tentar de novo. */
  async function retry() {
    const mine = begin();
    const prompt = greeting();
    try {
      opened(await connect(mine, true), mine, prompt, true);
      return false;
    } catch (cause) {
      if (disposed || mine !== run) return false;
      const failure = asFailure(cause);
      if (failure.code === 'unavailable') return true;
      session.error = describe(failure);
      session.become('failed');
      return false;
    }
  }

  /** O botão clicado no aviso sai da tela e levaria o teclado com ele. */
  function keepTyping(act?: () => void) {
    act?.();
    screen.focus();
  }

  function stopReconnecting() {
    run++;
    reconnection.stop();
    session.become('lost');
  }

  function endSearch() {
    session.searching = false;
    screen.endSearch();
  }

  function wheel(event: WheelEvent) {
    if (!event.ctrlKey) return;
    event.preventDefault();
    app.zoom(event.deltaY < 0 ? 1 : -1);
  }

  onMount(() => {
    void screen.open(container).then(() => {
      if (disposed) return;
      ready = true;
      return open();
    });
    const observer = new ResizeObserver(() => screen.fit());
    observer.observe(container);
    container.addEventListener('wheel', wheel, { passive: false, capture: true });
    return () => {
      disposed = true;
      reconnection.stop();
      session.screen = null;
      observer.disconnect();
      void connection?.close();
      screen.dispose();
    };
  });
</script>

<section class={['pane', { shared, focused }]} aria-label={tr('Terminal de {0}', session.title)} onfocusin={() => app.focusSession(session)}>
  {#if shared}
    <header>
      <StatusDot phase={session.phase} /><span>{session.title}</span>
      <button class="icon-btn" aria-label={tr('Fechar {0}', session.title)} onclick={() => app.closeSession(session)}><Icon name="close" size={14} /></button>
    </header>
  {/if}
  {#if session.offer}
    <div class="offer" role="alert">
      <p><b>{tr('Executar {0}?', session.offer.name)}</b><br />{tr('Este host executa o snippet ao conectar. Nesta conexão, ele ainda não foi executado.')}</p>
      <code class="mono">{session.offer.command}</code>
      <button class="btn" onclick={() => keepTyping(() => (session.offer = null))}>{tr('Não executar')}</button>
      <button class="btn primary" onclick={() => void app.snippets.runOffer(session)}>{tr('Executar')}</button>
    </div>
  {/if}
  <div class={['screen', { over: over() || session.phase === 'reconnecting' }]}><div bind:this={container}></div></div>

  {#if session.searching}
    <TerminalSearch {results} onfind={(query, direction) => screen.find(query, direction)} onclose={endSearch} />
  {/if}

  {#if session.phase === 'connecting' || session.phase === 'confirming'}
    <p class="opening"><StatusDot phase={session.phase} />{session.host ? tr('Conectando a {0}', session.title) : tr('Abrindo o terminal')}</p>
  {:else if over()}
    <div class={['notice', { bad: session.phase !== 'ended' }]} role="alert">
      <p>
        {#if session.phase === 'failed'}<b>{tr('Não foi possível conectar')}</b><br />{session.error}
        {:else if session.phase === 'lost'}<b>{tr('Conexão perdida')}</b><br />{tr('O servidor parou de responder. O que está na tela continua aqui.')}
        {:else}<b>{tr('Sessão encerrada')}</b><br />{exitCode ? tr('O shell terminou com o código {0}.', exitCode) : exitCode === null ? tr('O servidor encerrou a sessão.') : tr('O shell terminou.')}{/if}
      </p>
      <button class="btn" onclick={() => app.closeSession(session)}>{tr('Fechar')}</button>
      <button class="btn primary" onclick={open}>
        {session.phase === 'lost' ? tr('Reconectar') : session.phase === 'failed' ? tr('Tentar de novo') : session.host ? tr('Conectar de novo') : tr('Abrir de novo')}
      </button>
    </div>
  {:else if session.phase === 'reconnecting'}
    <div class="notice bad" role="alert">
      <p>
        <b>{tr('Conexão perdida')}</b><br />
        <!-- Quem usa um leitor de tela não precisa ouvir a contagem. -->
        <span aria-hidden="true">{session.retryAt === null ? tr('Tentando de novo…') : tr('Nova tentativa em {0} s.', Math.max(1, Math.ceil((session.retryAt - now) / 1000)))}</span>
      </p>
      <button class="btn" onclick={() => keepTyping(stopReconnecting)}>{tr('Parar')}</button>
      <button class="btn primary" disabled={session.retryAt === null} onclick={() => keepTyping(() => reconnection.hurry())}>{tr('Tentar agora')}</button>
    </div>
  {:else if session.refused}
    <div class="notice low" role="alert">
      <p><b>{tr('Este acesso não inclui o terminal')}</b><br />{tr('A conexão está aberta, mas o servidor não libera o terminal para você. Se os arquivos forem permitidos, eles abrem na aba Arquivos.')} {tr('Se a chave só executa um comando, abrir os arquivos o executa de novo.')}</p>
      <button class="btn" onclick={() => app.closeSession(session)}>{tr('Fechar')}</button>
      <button class="btn" onclick={() => app.showFiles(session)}>{tr('Abrir os arquivos')}</button>
    </div>
  {/if}
</section>

<style>
  .pane { position: relative; display: flex; flex-direction: column; min-height: 0; background: var(--bg); }
  .shared { animation: grow 0.38s var(--ease); }
  header { display: flex; align-items: center; gap: 8px; padding: 2px 6px 2px 14px; border-bottom: 1px solid var(--line); font-size: 14px; color: var(--dim); }
  header span { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .focused header { background: var(--panel); color: var(--ink); }
  /* Isola as camadas do xterm.js, que ficariam por cima dos avisos e bloqueariam os cliques. */
  .screen { flex: 1; min-height: 0; isolation: isolate; padding: 10px 6px 6px 12px; overflow: hidden; transition: opacity 0.3s; }
  /* O ajuste de linhas mede este elemento, que por isso não pode ter margem interna. */
  .screen > div { height: 100%; }
  .over { opacity: 0.5; }
  .opening { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; gap: 12px; color: var(--dim); pointer-events: none; animation: fade 0.3s 0.15s backwards; }
  .notice { position: absolute; inset: 16px 16px auto; display: flex; flex-wrap: wrap; align-items: center; gap: 10px; padding: 14px 16px; border: 1px solid var(--line); border-radius: 14px; background: var(--panel); box-shadow: 0 16px 40px #0006; animation: drop 0.35s var(--ease); }
  .shared .notice:not(.low) { top: 56px; }
  /* Acima do terminal, e não sobre ele: quem está digitando continua a ver a linha. */
  .offer { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin: 10px 12px 0; padding: 12px 14px; border: 1px solid var(--line); border-radius: 14px; background: var(--panel); animation: fade 0.2s; }
  .offer p { flex: 1 1 260px; }
  .offer code { flex: 1 1 100%; order: 1; max-height: 90px; padding: 8px 12px; overflow: auto; border-radius: 10px; background: var(--bg); overflow-wrap: anywhere; white-space: pre-wrap; user-select: text; }
  /* Embaixo, para não cobrir o que o servidor escreveu. */
  .low { inset: auto 16px 16px; }
  .bad { border-color: var(--bad); }
  .notice p { flex: 1 1 220px; user-select: text; }
  @keyframes drop { from { opacity: 0; transform: translateY(-14px); } }
  @keyframes grow { from { opacity: 0; transform: translateX(60px); } }
</style>
