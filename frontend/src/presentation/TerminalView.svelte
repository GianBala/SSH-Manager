<script lang="ts">
  import { FitAddon } from '@xterm/addon-fit';
  import { WebglAddon } from '@xterm/addon-webgl';
  import { Terminal } from '@xterm/xterm';
  import { onMount } from 'svelte';
  import { fly } from 'svelte/transition';
  import { createAcknowledger } from '../application/acknowledger';
  import type { TerminalGateway, TerminalSession } from '../application/terminal-gateway';
  import type { Connection, OpenFailure, SessionEnd } from '../domain/session';

  let {
    gateway,
    connection,
    onleave,
  }: { gateway: TerminalGateway; connection: Connection; onleave: () => void } = $props();

  let container: HTMLDivElement;
  let phase = $state<'connecting' | 'open' | 'ended' | 'failed'>('connecting');
  let failure = $state.raw<OpenFailure | null>(null);
  let end = $state.raw<SessionEnd | null>(null);

  let terminal: Terminal;
  let session: TerminalSession | null = null;
  let disposed = false;

  const awaitingTrust = $derived(failure?.code === 'unknownServer');
  const status = $derived(
    phase === 'connecting' ? 'Conectando'
    : phase === 'open' ? 'Conectada'
    : awaitingTrust ? 'Aguardando sua confirmação'
    : phase === 'failed' ? 'Não conectou'
    : end?.exitCode === null ? 'Conexão perdida'
    : 'Sessão encerrada',
  );

  async function open() {
    phase = 'connecting';
    failure = null;
    let opened: TerminalSession | null = null;
    // A saída pode chegar antes de a sessão ser devolvida; as confirmações esperam por ela.
    let early = 0;
    const acknowledge = createAcknowledger((bytes) => {
      if (opened) opened.acknowledge(bytes);
      else early += bytes;
    });
    try {
      opened = await gateway.open(connection, { cols: terminal.cols, rows: terminal.rows }, {
        data: (bytes) => terminal.write(bytes, () => acknowledge(bytes.length)),
        ended: (reason) => {
          end = reason;
          phase = 'ended';
        },
      });
      if (early > 0) opened.acknowledge(early);
      if (disposed) return void opened.close();
      session = opened;
      // O tamanho pode ter mudado enquanto a conexão abria.
      void session.resize({ cols: terminal.cols, rows: terminal.rows }).catch(() => {});
      if (phase === 'connecting') phase = 'open';
      terminal.focus();
    } catch (error) {
      failure = error as OpenFailure;
      phase = 'failed';
    }
  }

  async function trust() {
    if (failure?.code !== 'unknownServer') return;
    const { fingerprint } = failure.presented;
    try {
      await gateway.trust(connection.address, connection.port, fingerprint);
      await open();
    } catch (error) {
      failure = error as OpenFailure;
    }
  }

  onMount(() => {
    terminal = new Terminal({
      fontFamily: "'JetBrains Mono Variable', ui-monospace, monospace",
      fontSize: 14,
      cursorBlink: true,
      scrollback: 10_000,
      theme: { background: '#0c0c0d', foreground: '#ededf0', cursor: '#f4dc4f' },
    });
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    // A fonte precisa estar carregada antes de o terminal medir as células.
    const ready = document.fonts.load("14px 'JetBrains Mono Variable'").then(() => {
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
      return open();
    });
    void ready;

    const ignoreClosed = () => {};
    terminal.onData((data) => void session?.write(data).catch(ignoreClosed));
    terminal.onResize((size) => void session?.resize(size).catch(ignoreClosed));
    const observer = new ResizeObserver(() => {
      if (terminal.element && container.clientWidth > 0) fit.fit();
    });
    observer.observe(container);

    return () => {
      disposed = true;
      observer.disconnect();
      void session?.close();
      terminal.dispose();
    };
  });
</script>

<section>
  <header>
    <i class="dot {awaitingTrust ? 'waiting' : phase}"></i>
    <b>{connection.user}@{connection.address}</b>
    <span role="status">{status}</span>
    <button class="btn" onclick={onleave}>Fechar</button>
  </header>
  <div class="screen" bind:this={container}></div>

  {#if failure}
    <div class="notice" transition:fly={{ y: 16, duration: 260 }}>
      {#if failure.code === 'unknownServer'}
        <p>
          <b>Primeira conexão com este servidor</b><br />
          Confira se a impressão digital é a esperada.<br />
          <code>{failure.presented.fingerprint}</code>
        </p>
        <button class="btn" onclick={onleave}>Cancelar</button>
        <button class="btn primary" id="trust" onclick={trust}>Confiar e conectar</button>
      {:else if failure.code === 'serverChanged'}
        <p>
          <b>A identidade deste servidor mudou</b><br />
          A conexão foi bloqueada. Pode ser uma reinstalação do servidor ou alguém interceptando a conexão.<br />
          <code>{failure.presented.fingerprint}</code>
        </p>
        <button class="btn primary" onclick={onleave}>Não conectar</button>
      {:else}
        <p><b>Não foi possível conectar</b><br />{failure.message}</p>
        <button class="btn" onclick={onleave}>Voltar</button>
        <button class="btn primary" onclick={open}>Tentar de novo</button>
      {/if}
    </div>
  {/if}
</section>

<style>
  section { position: relative; height: 100%; display: grid; grid-template-rows: auto minmax(0, 1fr); }
  header { display: flex; align-items: center; gap: 10px; padding: 7px 12px 7px 16px; background: var(--panel); border-bottom: 1px solid var(--line); }
  header span { flex: 1; color: var(--dim); }
  .dot { width: 9px; height: 9px; border-radius: 50%; background: var(--live); }
  .dot.connecting { background: none; border: 2px solid var(--focus); border-right-color: transparent; animation: spin 0.7s linear infinite; }
  .dot.waiting { background: var(--accent); }
  .dot.failed, .dot.ended { border-radius: 2px; background: var(--bad); }
  /* Isola as camadas do xterm.js, que ficariam por cima dos avisos e bloqueariam os cliques. */
  .screen { isolation: isolate; padding: 10px 6px 6px 12px; background: #0c0c0d; overflow: hidden; }
  .notice { position: absolute; left: 16px; right: 16px; bottom: 16px; display: flex; flex-wrap: wrap; align-items: center; gap: 10px; padding: 14px 16px; border-radius: 14px; background: var(--panel); border: 1px solid var(--line); box-shadow: 0 16px 40px #0006; }
  .notice p { flex: 1 1 320px; }
  code { font-family: var(--mono); font-size: 13px; overflow-wrap: anywhere; }
  @keyframes spin { to { transform: rotate(1turn); } }
</style>
