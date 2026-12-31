// Gera AVISOS-DE-TERCEIROS.txt, com o que o programa leva dentro e a licença de cada parte.
// Rode depois de mudar uma dependência: npm run avisos
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { fingerprint } from './conferir.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '../..');
const read = (path) => readFileSync(path, 'utf8').replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n');
const run = (command, args, cwd = join(root, 'backend')) => execFileSync(command, args, { encoding: 'utf8', maxBuffer: 1 << 28, cwd });

/** Os arquivos de licença de uma pasta, inclusive os de uma subpasta de licenças. */
function texts(folder) {
  const found = [];
  for (const name of readdirSync(folder).sort()) {
    const path = join(folder, name);
    if (/^licen[sc]es?$/i.test(name) && statSync(path).isDirectory()) found.push(...readdirSync(path).sort().map((n) => join(path, n)));
    else if (/^(un)?licen[sc]e|^copying|^copyright|^notice/i.test(name) && !/\.(rs|js|ts|html)$/i.test(name)) found.push(path);
  }
  return found.filter((path) => statSync(path).isFile()).map((path) => read(path).trim()).filter(Boolean);
}

const linux = 'x86_64-unknown-linux-gnu';

/** As bibliotecas em Rust que um projeto leva dentro, em cada sistema. */
function crates(folder, project, targets) {
  const found = new Map();
  for (const target of targets) {
    const { packages, resolve } = JSON.parse(run('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', target], folder));
    const byId = new Map(packages.map((p) => [p.id, p]));
    const nodes = new Map(resolve.nodes.map((n) => [n.id, n]));
    const pending = [packages.find((p) => p.name === project && !p.source).id];
    const seen = new Set(pending);
    while (pending.length) {
      const id = pending.pop();
      const p = byId.get(id);
      if (p.source) found.set(`${p.name} ${p.version}`, p);
      for (const { pkg, dep_kinds } of nodes.get(id).deps) {
        // Só o que é usado na execução: nem testes, nem ferramentas de compilação.
        if (seen.has(pkg) || !dep_kinds.some(({ kind }) => kind === null)) continue;
        seen.add(pkg);
        pending.push(pkg);
      }
    }
  }
  return [...found.values()].map((p) => ({
    name: p.name,
    version: p.version,
    license: p.license ?? 'ver o texto',
    link: p.source.startsWith('git+') ? p.repository : `https://crates.io/crates/${p.name}/${p.version}`,
    authors: p.authors.map((a) => a.replace(/\s*<[^>]*>/, '')).join(', '),
    texts: texts(dirname(p.manifest_path)),
  }));
}

/**
 * O plugin de mídia que o Tauri põe no pacote do Linux, com o que ele leva dentro. Ele vem pronto
 * na ferramenta do Tauri, então a versão certa é a que esta anuncia.
 */
function linuxPlugin() {
  const checked = '2.13.1';
  const { version } = JSON.parse(read(join(root, 'frontend/node_modules/@tauri-apps/cli/package.json')));
  if (version !== checked)
    throw new Error(
      `O Tauri mudou de ${checked} para ${version}. Veja a versão do plugin em https://github.com/tauri-apps/tauri/tree/tauri-cli-v${version}/crates/tauri-bundler/src/bundle/linux/gst-plugin, atualize avisos/plugin-do-linux e depois este número`,
    );
  return crates(join(here, 'plugin-do-linux'), 'plugin-do-linux', [linux]);
}

/** Os pacotes da interface que entram no programa, com o que eles usam. */
function modules() {
  const lock = JSON.parse(read(join(root, 'frontend/package-lock.json'))).packages;
  const pending = [...Object.keys(lock[''].dependencies), 'svelte'];
  const seen = new Set(pending);
  const found = [];
  while (pending.length) {
    const name = pending.pop();
    const folder = join(root, 'frontend/node_modules', name);
    const { version, license, author, dependencies = {} } = JSON.parse(read(join(folder, 'package.json')));
    found.push({ name, version, license, link: `https://www.npmjs.com/package/${name}/v/${version}`, authors: author?.name ?? author ?? '', texts: texts(folder) });
    for (const other of Object.keys(dependencies)) {
      if (seen.has(other) || !existsSync(join(root, 'frontend/node_modules', other))) continue;
      seen.add(other);
      pending.push(other);
    }
  }
  return found;
}

/** O que a biblioteca padrão do Rust usa na execução. A lista dela inclui também ferramentas de teste. */
const insideRust = /^(addr2line|adler2|cfg-if|foldhash|gimli|hashbrown|libc|memchr|miniz_oxide|object|rustc-demangle|rustc-literal-escaper)-(\d.*)$/;

const plain = (html) =>
  html
    .replace(/<head>[\s\S]*?<\/head>/, '')
    .replace(/<[^>]+>/g, '')
    .replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#(\d+);/g, (_, code) => String.fromCodePoint(code)).replace(/&amp;/g, '&')
    .replace(/[ \t]+$/gm, '').replace(/\n{3,}/g, '\n\n').trim();

function rust() {
  const html = read(join(run('rustc', ['--print', 'sysroot']).trim(), 'share/doc/rust/COPYRIGHT-library.html'));
  const [own, ...others] = html.split(/(?=<h2 id="out-of-tree-dependencies">|<h3>📦 )/);
  const version = run('rustc', ['--version']).split(' ')[1];
  const standard = { name: 'Biblioteca padrão do Rust', version, license: 'MIT OR Apache-2.0', link: 'https://github.com/rust-lang/rust', authors: '', texts: [plain(own)] };
  const used = others.flatMap((section) => {
    const [, name, number] = insideRust.exec(plain(/<h3>📦 (.*?)<\/h3>/.exec(section)?.[1] ?? '')) ?? [];
    if (!name) return [];
    const license = plain(/<b>License:<\/b>(.*?)<\/p>/.exec(section)?.[1] ?? 'ver o texto');
    return { name, version: number, license, link: `https://crates.io/crates/${name}/${number}`, authors: '', texts: [...section.matchAll(/<pre>([\s\S]*?)<\/pre>/g)].map((m) => plain(m[1])).filter(Boolean) };
  });
  if (used.length < 8) throw new Error('A lista de licenças do Rust mudou de formato');
  return [standard, ...used];
}

const loader = { name: 'Microsoft Edge WebView2 Loader', version: '(Windows)', license: 'BSD-3-Clause', link: 'https://www.nuget.org/packages/Microsoft.Web.WebView2', authors: '', texts: [read(join(here, 'webview2-loader.txt')).trim()] };
const order = (a, b) => (a.name.toLowerCase() < b.name.toLowerCase() ? -1 : a.name.toLowerCase() > b.name.toLowerCase() ? 1 : a.version < b.version ? -1 : 1);
const fromCargo = [...new Map([...crates(join(root, 'backend'), 'ssh-manager', ['x86_64-pc-windows-msvc', linux]), ...linuxPlugin()].map((p) => [`${p.name} ${p.version}`, p])).values()];
const [standard, ...inside] = rust();
const listed = new Set(fromCargo.map((p) => `${p.name} ${p.version}`));
const parts = [...[...fromCargo, ...inside.filter((p) => !listed.has(`${p.name} ${p.version}`))].sort(order), ...modules().sort(order), standard, loader];

// O mesmo texto aparece uma vez só, com a lista de quem o usa.
const groups = new Map();
const bare = [];
for (const part of parts) {
  const label = `${part.name} ${part.version}`;
  if (!part.texts.length) bare.push(part);
  for (const text of new Set(part.texts)) {
    const key = text.replace(/\s+/g, ' ');
    if (!groups.has(key)) groups.set(key, { text, users: [] });
    groups.get(key).users.push(label);
  }
}

// O aplicativo separa o arquivo por esta linha, em src/domain/notices.ts.
const line = '#'.repeat(80);
if ([...groups.values()].some(({ text }) => text.includes(line))) throw new Error('Um texto contém a linha separadora');
const out = [
  'AVISOS DE TERCEIROS',
  '',
  'O SSH Manager inclui os componentes abaixo. Cada um pertence aos seus autores e segue a',
  'própria licença. O código-fonte de cada componente está no endereço indicado. Nenhum foi',
  'modificado.',
  '',
  `Dependências: ${fingerprint(root)}`,
  '',
  line,
  'COMPONENTES',
  line,
  '',
  ...parts.map((p) => `${p.name} ${p.version}\n    ${p.license}\n    ${p.link}`),
  '',
  line,
  'SEM ARQUIVO DE LICENÇA NO PACOTE',
  line,
  '',
  'Estes informam só o nome da licença. O texto dela está entre os textos abaixo.',
  '',
  ...bare.map((p) => `${p.name} ${p.version} (${p.license})${p.authors ? `\n    Autores: ${p.authors}` : ''}`),
  '',
  ...[...groups.values()].flatMap(({ text, users }) => [line, users.join(', '), line, '', text, '']),
].join('\n');
writeFileSync(join(root, 'AVISOS-DE-TERCEIROS.txt'), out);
console.log(`${parts.length} componentes, ${groups.size} textos, ${bare.length} sem arquivo, ${Math.round(out.length / 1024)} kB`);
console.log(bare.map((p) => `${p.name} (${p.license})`).join('\n'));
