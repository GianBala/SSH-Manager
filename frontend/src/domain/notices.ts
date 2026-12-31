/** Um componente incluído no aplicativo e o que a licença dele pede para mostrar. */
export interface Notice {
  name: string;
  license: string;
  link: string;
  /** Vazio quando o componente informa só o nome da licença. */
  texts: string[];
}

/** Separa por componente o AVISOS-DE-TERCEIROS.txt, gerado por avisos/gerar.mjs. */
export function readNotices(file: string): Notice[] {
  const [, , list = '', , , ...groups] = file.split(`${'#'.repeat(80)}\n`);
  const texts = new Map<string, string[]>();
  for (let i = 0; i + 1 < groups.length; i += 2) {
    for (const name of groups[i]!.trim().split(', ')) texts.set(name, [...(texts.get(name) ?? []), groups[i + 1]!.trim()]);
  }
  return [...list.matchAll(/^(\S.*)\n {4}(.+)\n {4}(.+)$/gm)].map(([, name, license, link]) => ({
    name: name!,
    license: license!,
    link: link!,
    texts: texts.get(name!) ?? [],
  }));
}
