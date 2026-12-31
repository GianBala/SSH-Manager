import { tr } from '../domain/i18n';
import { FitAddon } from '@xterm/addon-fit';
import { SearchAddon } from '@xterm/addon-search';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { WebglAddon } from '@xterm/addon-webgl';
import { Terminal } from '@xterm/xterm';
import { cleanPaste } from '../domain/paste';
import { remoteCopy } from '../domain/remote-copy';
import type { Settings } from '../domain/settings';
import { shortcut } from './shortcuts';
import { BUILT_IN_FONT, fontStack, themes } from './terminal-themes';

export interface TerminalEvents {
  /** O usuário digitou ou colou, ou o terminal respondeu a uma pergunta do programa. */
  data(data: string): void;
  /** O usuário colou pelo sistema, como com o botão do meio no Linux. */
  paste(text: string): void;
  resize(size: { cols: number; rows: number }): void;
  openLink(url: string): void;
  /** O servidor pediu para copiar um texto. */
  copy(text: string): void;
  results(at: number, count: number): void;
}

/** Fora da tela alternativa, esta sequência levaria o cursor ao topo, por cima do que está na tela. */
const LEAVE_ALTERNATE = '\x1b[?1049l';
/** Desliga o que um programa interrompido deixou ligado, como o mouse. */
const RECOVER = `\x1b[!p${[1, 1000, 1002, 1003, 1004, 1006, 2004].map((m) => `\x1b[?${m}l`).join('')}\x1b[0m\r\n`;

/** O xterm.js com o que o aplicativo usa dele. */
export class TerminalScreen {
  readonly #terminal: Terminal;
  readonly #fit = new FitAddon();
  readonly #search = new SearchAddon({ highlightLimit: 2000 });
  #container: HTMLElement | null = null;
  #match: string;

  constructor(
    settings: Settings,
    private readonly events: TerminalEvents,
  ) {
    this.#match = themes[settings.terminalTheme].match;
    // Links só abrem com Ctrl, para um clique de seleção não abrir uma página sem querer.
    const activate = (event: MouseEvent, url: string) => event.ctrlKey && events.openLink(url);
    const hover = (_event: MouseEvent, url: string) => this.#hint(tr('Ctrl+clique abre {0}', url));
    const leave = () => this.#hint('');
    this.#terminal = new Terminal({
      ...appearance(settings),
      allowProposedApi: true,
      cursorBlink: true,
      scrollback: 10_000,
      linkHandler: { activate, hover, leave },
    });
    this.#terminal.loadAddon(this.#fit);
    this.#terminal.loadAddon(this.#search);
    this.#terminal.loadAddon(new WebLinksAddon(activate, { hover, leave }));
    this.#terminal.parser.registerOscHandler(52, (sequence) => {
      const text = remoteCopy(sequence);
      if (text) events.copy(text);
      return true;
    });
    this.#terminal.attachCustomKeyEventHandler((event) => {
      const action = shortcut(event);
      // No vim ou no less, Ctrl+F vira página, e não há histórico para procurar.
      if (action === 'search') return this.#terminal.buffer.active.type === 'alternate';
      // Ctrl+R e afins são do shell; só não podem chegar ao navegador embutido.
      return action === null || action === 'blocked';
    });
    this.#terminal.onData(events.data);
    this.#terminal.onResize(events.resize);
    this.#search.onDidChangeResults(({ resultIndex, resultCount }) => events.results(resultIndex, resultCount));
  }

  #hint(text: string) {
    if (this.#container) this.#container.title = text;
  }

  get size() {
    return { cols: this.#terminal.cols, rows: this.#terminal.rows };
  }

  /** Começa a desenhar, depois que a fonte carregar. */
  async open(container: HTMLElement): Promise<void> {
    await document.fonts.load(`14px '${BUILT_IN_FONT}'`);
    this.#container = container;
    // O xterm.js colaria o texto como veio, com as sequências de controle.
    container.addEventListener('paste', (event) => this.#pasted(event), { capture: true });
    this.#terminal.open(container);
    try {
      const webgl = new WebglAddon();
      webgl.onContextLoss(() => webgl.dispose());
      this.#terminal.loadAddon(webgl);
    } catch {
      // Sem WebGL, o xterm.js desenha com elementos da página.
    }
    this.fit();
  }

  /** Ajusta linhas e colunas ao espaço disponível. */
  fit() {
    // Escondido, o tamanho é zero, e isso não pode chegar ao servidor.
    if (this.#terminal.element && this.#container?.clientWidth) this.#fit.fit();
  }

  apply(settings: Settings) {
    this.#match = themes[settings.terminalTheme].match;
    Object.assign(this.#terminal.options, appearance(settings));
    this.fit();
  }

  write(data: Uint8Array, drawn: () => void) {
    this.#terminal.write(data, drawn);
  }

  /** Volta ao estado normal depois que a conexão cai no meio de um programa. O que está na tela continua lá. */
  recover(): Promise<void> {
    return new Promise((resolve) => {
      // Espera a saída que ainda está na fila.
      this.#terminal.write('', () => {
        const inside = this.#terminal.buffer.active.type === 'alternate';
        this.#terminal.write((inside ? LEAVE_ALTERNATE : '') + RECOVER, resolve);
      });
    });
  }

  focus() {
    this.#terminal.focus();
  }

  /** O shell avisou que separa o que é colado do que é digitado. Sem isso, uma quebra de linha executa. */
  get protectsPaste() {
    return this.#terminal.modes.bracketedPasteMode;
  }

  paste(text: string) {
    this.#terminal.paste(cleanPaste(text));
  }

  #pasted(event: ClipboardEvent) {
    event.preventDefault();
    event.stopImmediatePropagation();
    this.events.paste(event.clipboardData?.getData('text/plain') ?? '');
  }

  get selection() {
    return this.#terminal.getSelection();
  }

  /** Procura a partir do resultado atual. `typing` mantém o atual enquanto ele ainda servir. */
  find(query: string, direction: 'next' | 'previous' | 'typing') {
    const decorations = {
      matchBackground: this.#match, matchOverviewRuler: this.#match, activeMatchColorOverviewRuler: '#a85f00',
    };
    if (direction === 'next') this.#search.findNext(query, { decorations });
    else this.#search.findPrevious(query, { decorations, incremental: direction === 'typing' });
  }

  endSearch() {
    this.#search.clearDecorations();
    this.#terminal.clearSelection();
  }

  /** Tudo o que ainda está no histórico, sem cores e sem quebrar as linhas longas. */
  text(): string {
    const buffer = this.#terminal.buffer.normal;
    const lines: string[] = [];
    for (let i = 0; i < buffer.length; i++) {
      const line = buffer.getLine(i);
      if (!line) continue;
      const continues = buffer.getLine(i + 1)?.isWrapped ?? false;
      const text = line.translateToString(!continues);
      if (line.isWrapped && lines.length) lines[lines.length - 1] += text;
      else lines.push(text);
    }
    return `${lines.join('\n').trimEnd()}\n`;
  }

  dispose() {
    this.#terminal.dispose();
  }
}

function appearance({ terminalTheme, fontFamily, fontSize }: Settings) {
  const { colors, scheme } = themes[terminalTheme];
  return {
    theme: colors,
    fontFamily: fontStack(fontFamily),
    fontSize,
    // Os programas escolhem cores pensando em fundo escuro; no claro, elas são ajustadas.
    minimumContrastRatio: scheme === 'light' ? 4.5 : 1,
  };
}
