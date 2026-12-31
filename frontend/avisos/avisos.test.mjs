import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect, test } from 'vitest';
import { readNotices } from '../src/domain/notices.ts';
import { fingerprint } from './conferir.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '../..');
const notices = readFileSync(join(root, 'AVISOS-DE-TERCEIROS.txt'), 'utf8').replace(/\r\n/g, '\n');

test('os avisos de terceiros acompanham as dependências', () => {
  expect(notices, 'as dependências mudaram: rode npm run avisos').toContain(`Dependências: ${fingerprint(root)}\n`);
});

test('o aplicativo separa a licença de cada componente', () => {
  const list = readNotices(notices);
  expect(list.length).toBe(notices.match(/^ {4}https:/gm).length);
  expect(new Set(list.map((n) => n.name)).size).toBe(list.length);
  const text = (name) => list.find((n) => n.name.startsWith(`${name} `)).texts.join();
  expect(text('svelte')).toContain('Permission is hereby granted');
  expect(text('@fontsource-variable/hanken-grotesk')).toMatch(/SIL Open Font License/i);
  expect(text('option-ext')).toContain('Mozilla Public License');
  // O plugin que o Tauri põe pronto no pacote do Linux, e o que ele leva dentro.
  expect(text('gst-plugin-tauri')).toContain('Tauri Apps Contributors');
  expect(text('gstreamer')).toContain('Permission is hereby granted');
  expect(list.filter((n) => !n.texts.length).length).toBeLessThan(25);
  // Nenhum texto do arquivo fica sem dono na tela.
  const shown = new Set(list.flatMap((n) => n.texts));
  expect(shown.size).toBe((notices.split(`${'#'.repeat(80)}\n`).length - 5) / 2);
});
