<script lang="ts">
  import { tr } from '../domain/i18n';
  import { onMount, untrack } from 'svelte';
  import { createAcknowledger } from '../application/acknowledger';
  import type { TerminalSession } from '../application/gateways';
  import { createWriteQueue } from '../application/write-queue';
  import { asFailure, describe } from '../domain/failure';
  import { excerpt } from '../domain/paste';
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
  let error = $state<string | null>(null);
  let exitCode = $state<number | null>(null);
  let results = $state.raw({ at: -1, count: 0 });
  let connection: TerminalSession | null = null;
  let typedAt = 0;
  let disposed = false;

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
    session.reconnect = () => void open();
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

  function connect() {
    let opened: TerminalSession | null = null;
    // A saída pode chegar antes de a sessão ser devolvida; as confirmações esperam por ela.
    let early = 0;
    const acknowledge = createAcknowledger((bytes) => {
      if (opened) opened.acknowledge(bytes);
      else early += bytes;
    });
    const output = {
      data(bytes: Uint8Array) {
        greeted();
        screen.write(bytes, () => acknowledge(bytes.length));
      },
      refused: () => (session.refused = true),
      ended: (end: { exitCode: number | null }) => finished(end.exitCode),
    };
    const { connections } = app.gateways;
    const opening = session.host
      ? connections.openTerminal(session.host.id, screen.size, output)
      : connections.openLocalTerminal(screen.size, output);
    return opening.then((result) => {
      opened = result;
      if (early > 0) opened.acknowledge(early);
      return opened;
    });
  }

  function finished(code: number | null) {
    connection = null;
    session.remoteId = null;
    exitCode = code;
    session.become(code === null ? 'lost' : 'ended');
    if (code !== null && Date.now() - typedAt < JUST_TYPED) app.closeSession(session);
  }

  async function open() {
    const again = over();
    session.become('connecting');
    session.refused = false;
    error = null;
    const prompt = greeting();
    if (again) {
      screen.recover();
      // O botão que pediu a reconexão sai da tela e levaria o teclado com ele.
      screen.focus();
    }
    try {
      const opened = session.host
        ? await app.connecting(session.host, connect, (waiting) => session.become(waiting ? 'confirming' : 'connecting'))
        : await connect();
      if (disposed) return void opened.close();
      // Um shell que termina na hora avisa o fim antes de a abertura ser concluída.
      if (session.phase !== 'connecting') return;
      connection = opened;
      session.remoteId = opened.id;
      // O tamanho pode ter mudado enquanto a conexão abria.
      void opened.resize(screen.size).catch(() => {});
      session.become('open');
      void session.panes?.remote.refresh();
      void prompt.then(() => {
        if (session.takesCommands) void app.snippets.connected(session);
      });
    } catch (cause) {
      if (disposed) return;
      const failure = asFailure(cause);
      if (failure.code === 'cancelled') return again ? session.become('lost') : app.closeSession(session);
      error = describe(failure);
      session.become('failed');
    }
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
  <div class={['screen', { over: over() }]}><div bind:this={container}></div></div>

  {#if session.searching}
    <TerminalSearch {results} onfind={(query, direction) => screen.find(query, direction)} onclose={endSearch} />
  {/if}

  {#if session.phase === 'connecting' || session.phase === 'confirming'}
    <p class="opening"><StatusDot phase={session.phase} />{session.host ? tr('Conectando a {0}', session.title) : tr('Abrindo o terminal')}</p>
  {:else if over()}
    <div class={['notice', { bad: session.phase !== 'ended' }]} role="alert">
      <p>
        {#if session.phase === 'failed'}<b>{tr('Não foi possível conectar')}</b><br />{error}
        {:else if session.phase === 'lost'}<b>{tr('Conexão perdida')}</b><br />{tr('O servidor parou de responder. O que está na tela continua aqui.')}
        {:else}<b>{tr('Sessão encerrada')}</b><br />{exitCode ? tr('O shell terminou com o código {0}.', exitCode) : tr('O shell terminou.')}{/if}
      </p>
      <button class="btn" onclick={() => app.closeSession(session)}>{tr('Fechar')}</button>
      <button class="btn primary" onclick={open}>
        {session.phase === 'lost' ? tr('Reconectar') : session.phase === 'failed' ? tr('Tentar de novo') : session.host ? tr('Conectar de novo') : tr('Abrir de novo')}
      </button>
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
  /* Embaixo, para não cobrir o que o servidor escreveu. */
  .low { inset: auto 16px 16px; }
  .bad { border-color: var(--bad); }
  .notice p { flex: 1 1 220px; user-select: text; }
  @keyframes drop { from { opacity: 0; transform: translateY(-14px); } }
  @keyframes grow { from { opacity: 0; transform: translateX(60px); } }
</style>
