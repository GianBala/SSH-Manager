import { expect, test } from 'vitest';

type Layer = 'domain' | 'application' | 'infrastructure' | 'presentation';

/** O que cada camada pode importar. As dependências apontam sempre para dentro. */
const allowed: Record<Layer, { layers: Layer[]; packages: RegExp | null }> = {
  domain: { layers: ['domain'], packages: null },
  application: { layers: ['domain', 'application'], packages: null },
  infrastructure: { layers: ['domain', 'application', 'infrastructure'], packages: /^@tauri-apps\// },
  presentation: { layers: ['domain', 'application', 'presentation'], packages: /^(svelte|@xterm)(\/|$)/ },
};

const files = import.meta.glob<string>('./*/**/*.{ts,svelte}', {
  query: '?raw',
  import: 'default',
  eager: true,
});

function violations(path: string, source: string): string[] {
  const layer = path.split('/')[1] as Layer;
  const rule = allowed[layer];
  if (!rule) return [`${path}: camada desconhecida`];
  const imports = [...source.matchAll(/\b(?:from|import)\s*\(?\s*['"]([^'"]+)['"]/g)].map((m) => m[1]!);
  return imports
    .filter((name) => {
      // Um texto do projeto, como a licença, é dado e não dependência.
      if (layer === 'infrastructure' && name.endsWith('?raw')) return false;
      if (!name.startsWith('.')) return !rule.packages?.test(name);
      const target = new URL(name, `file:///${path.slice(2)}`).pathname.split('/')[1] as Layer;
      return !rule.layers.includes(target);
    })
    .map((name) => `${path} importa ${name}`);
}

test('nenhuma camada depende de outra na direção errada', () => {
  const sources = Object.entries(files).filter(([path]) => !path.endsWith('.test.ts'));
  expect(sources.length).toBeGreaterThan(5);
  expect(sources.flatMap(([path, source]) => violations(path, source))).toEqual([]);
});

test('a regra reconhece violações', () => {
  expect(violations('./domain/a.ts', "import { x } from '../application/x';")).toHaveLength(1);
  expect(violations('./presentation/A.svelte', "import { x } from '../infrastructure/x';")).toHaveLength(1);
  expect(violations('./presentation/A.svelte', "import { invoke } from '@tauri-apps/api/core';")).toHaveLength(1);
  expect(violations('./application/a.ts', "import type { X } from '../domain/x';")).toEqual([]);
});
