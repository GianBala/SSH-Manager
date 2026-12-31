import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: '127.0.0.1', fs: { allow: ['..'] } },
  // Motores mínimos: WebView2 atual no Windows e WebKitGTK 2.46 no Linux, que o Ubuntu 22.04 recebe
  // nas atualizações de segurança. Com alvos mais antigos, o `light-dark()` seria convertido para uma
  // forma que ignora o `color-scheme` de dentro da página, e a sessão tem o tema dela.
  build: { target: ['chrome123', 'safari18'] },
});
