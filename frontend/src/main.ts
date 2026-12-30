import '@fontsource-variable/hanken-grotesk';
import '@fontsource-variable/jetbrains-mono';
import '@xterm/xterm/css/xterm.css';
import './presentation/theme.css';
import { mount } from 'svelte';
import { tauriTerminalGateway } from './infrastructure/tauri-terminal-gateway';
import App from './presentation/App.svelte';

const target = document.getElementById('app');
if (!target) throw new Error('elemento #app não encontrado');

export default mount(App, { target, props: { gateway: tauriTerminalGateway } });
