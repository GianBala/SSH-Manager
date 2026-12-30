import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: '127.0.0.1' },
  // Motores mínimos: WebView2 atual no Windows e WebKitGTK do Ubuntu 22.04 no Linux.
  build: { target: ['chrome111', 'safari16.4'] },
});
