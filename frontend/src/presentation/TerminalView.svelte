<script lang="ts">
  import { FitAddon } from '@xterm/addon-fit';
  import { WebglAddon } from '@xterm/addon-webgl';
  import { Terminal } from '@xterm/xterm';
  import { onMount, untrack } from 'svelte';
  import { createAcknowledger } from '../application/acknowledger';
  import type { TerminalSession } from '../application/gateways';
  import { asFailure, describe } from '../domain/failure';
  import { login } from '../domain/host';
  import type { AppState, Session } from './app-state.svelte';
  import StatusDot from './StatusDot.svelte';

  let { app, session: tab, active }: { app: AppState; session: Session; active: boolean } = $props();

  let root: HTMLElement;
  let container: HTMLDivElement;
  let error = $state<string | null>(null);

  const terminal = new Terminal({
    fontFamily: "'JetBrains Mono Variable', ui-monospace, monospace",
    fontSize: 14,
    cursorBlink: true,
    scrollback: 10_000,
    theme: { background: '#0c0c0d', foreground: '#ededf0', cursor: '#f4dc4f' },
  });
  let connection: TerminalSession | null = null;
  let disposed = false;

  const status = {
    connecting: 'Conectando',
    confirming: 'Aguardando sua confirmação',
    open: 'Conectada',
    ended: 'Sessão encerrada',
    lost: 'Conexão perdida',
    failed: 'Não conectou',
  };

  $effect(() => {
    // Uma janela aberta tem prioridade sobre o terminal; ao fechar, ela devolve o foco.
    if (active && app.dialogs.length === 0) terminal.focus();
  });

  function openTerminal() {
    let opened: TerminalSession | null = null;
    // A saída pode chegar antes de a sessão ser devolvida; as confirmações esperam por ela.
    let early = 0;
    const acknowledge = createAcknowledger((bytes) => {
      if (opened) opened.acknowledge(bytes);
      else early += bytes;
    });
    const size = { cols: terminal.cols, rows: terminal.rows };
    return app.gateways.connections
      .openTerminal(tab.host.id, size, {
        data: (bytes) => terminal.write(bytes, () => acknowledge(bytes.length)),
        ended: ({ exitCode }) => (tab.phase = exitCode === null ? 'lost' : 'ended'),
      })
      .then((result) => {
        opened = result;
        if (early > 0) opened.acknowledge(early);
        return opened;
      });
  }

  async function open() {
    tab.phase = 'connecting';
    error = null;
    try {
      const opened = await app.connecting(tab.host, openTerminal, (waiting) => {
        tab.phase = waiting ? 'confirming' : 'connecting';
      });
      if (disposed) return void opened.close();
      connection = opened;
      // O tamanho pode ter mudado enquanto a conexão abria.
      void connection.resize({ cols: terminal.cols, rows: terminal.rows }).catch(() => {});
      if (tab.phase === 'connecting') tab.phase = 'open';
    } catch (cause) {
      if (disposed) return;
      const failure = asFailure(cause);
      if (failure.code === 'cancelled') return app.closeSession(tab.id);
      error = describe(failure);
      tab.phase = 'failed';
    }
  }

  /** O terminal cresce a partir do cartão que o abriu. */
  function reveal() {
    const from = tab.origin;
    if (!from || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const to = root.getBoundingClientRect();
    const px = (value: number) => `${Math.max(0, value)}px`;
    const start = [from.top - to.top, to.right - from.right, to.bottom - from.bottom, from.left - to.left];
    root.animate(
      [{ clipPath: `inset(${start.map(px).join(' ')} round 14px)` }, { clipPath: 'inset(0px 0px 0px 0px round 0px)' }],
      { duration: 460, easing: 'cubic-bezier(.2,.8,.2,1)' },
    );
  }

  onMount(() => {
    untrack(reveal);
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    // A fonte precisa estar carregada antes de o terminal medir as células.
    void document.fonts.load("14px 'JetBrains Mono Variable'").then(() => {
      if (disposed) return;
      terminal.open(container);
      try {
        const webgl = new WebglAddon();
        webgl.onContextLoss(() => webgl.dispose());
        terminal.loadAddon(webgl);
      } catch {
        // Sem WebGL, o xterm.js desenha com elementos da página.
      }
      fit.fit();
      if (active) terminal.focus();
      return open();
    });

    const ignoreClosed = () => {};
    terminal.onData((data) => void connection?.write(data).catch(ignoreClosed));
    terminal.onResize((size) => void connection?.resize(size).catch(ignoreClosed));
    const observer = new ResizeObserver(() => {
      // Uma aba escondida tem tamanho zero, que não pode chegar ao servidor.
      if (terminal.element && container.clientWidth > 0) fit.fit();
    });
    observer.observe(container);

    return () => {
      disposed = true;
      observer.disconnect();
      void connection?.close();
      terminal.dispose();
    };
  });
</script>

<section class={{ hidden: !active }} bind:this={root} aria-label="Terminal de {tab.title}">
  <header>
    <StatusDot phase={tab.phase} />
    <b>{tab.title}</b>
    <span class="login">{login(tab.host.details)}</span>
    <span role="status">{status[tab.phase]}</span>
  </header>
  <div class="screen" bind:this={container}></div>

  {#if error}
    <div class="notice" role="alert">
      <p><b>Não foi possível conectar</b><br />{error}</p>
      <button class="btn" onclick={() => app.closeSession(tab.id)}>Fechar</button>
      <button class="btn primary" onclick={open}>Tentar de novo</button>
    </div>
  {/if}
</section>

<style>
  section { position: absolute; inset: 0; display: grid; grid-template-rows: auto minmax(0, 1fr); background: var(--bg); }
  .hidden { display: none; }
  header { display: flex; align-items: center; gap: 10px; min-height: 46px; padding: 7px 16px; background: var(--panel); border-bottom: 1px solid var(--line); }
  header b, .login { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .login { flex: 1; }
  header span { font-size: 14px; color: var(--dim); }
  /* Isola as camadas do xterm.js, que ficariam por cima dos avisos e bloqueariam os cliques. */
  .screen { isolation: isolate; padding: 10px 6px 6px 12px; background: #0c0c0d; overflow: hidden; }
  .notice { position: absolute; left: 16px; right: 16px; bottom: 16px; display: flex; flex-wrap: wrap; align-items: center; gap: 10px; padding: 14px 16px; border: 1px solid var(--bad); border-radius: 14px; background: var(--panel); box-shadow: 0 16px 40px #0006; animation: rise 0.35s var(--ease); }
  .notice p { flex: 1 1 320px; user-select: text; }
</style>
