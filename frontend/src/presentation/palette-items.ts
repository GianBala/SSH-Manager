import { tr } from '../domain/i18n';
import { label, login, recent } from '../domain/host';
import { matches } from '../domain/matches';
import type { AppState, PaletteMode } from './app-state.svelte';
import type { IconName } from './icons';
import { sections } from './sections';

export interface PaletteItem {
  name: string;
  detail: string;
  icon: IconName;
  run: () => void;
}

/** Tudo o que pode ser feito a partir da paleta, do mais provável ao menos. */
export function paletteItems(app: AppState, mode: PaletteMode): PaletteItem[] {
  const open = (host: Parameters<AppState['openSession']>[0]) => (mode === 'split' ? app.splitWith(host) : app.openSession(host));
  const used = recent(app.hosts, app.hosts.length);
  const hosts = [...used, ...app.hosts.filter((h) => !used.includes(h))];
  const places: PaletteItem[] = [
    ...hosts.map((host) => ({ name: label(host.details), detail: login(host.details), icon: 'host' as const, run: () => open(host) })),
    { name: tr('Terminal local'), detail: tr('este computador'), icon: 'terminal', run: () => open(null) },
  ];
  if (mode !== 'all') return places;

  const action = (name: string, icon: IconName, run: () => void): PaletteItem => ({ name, detail: tr('ação'), icon, run });
  const active = app.active;
  return [
    ...app.tabs
      .filter((tab) => tab !== active)
      .map((tab) => ({ name: tab.focused.title, detail: tr('ir para a sessão'), icon: 'right' as const, run: () => app.show(tab.focused) })),
    ...places,
    ...(active
      ? [
          ...(active.focused.host
            ? [
                active.mode === 'files'
                  ? action(tr('Ver o terminal'), 'terminal', () => app.showMode(active, 'terminal'))
                  : action(tr('Ver os arquivos'), 'folder', () => app.showMode(active, 'files')),
              ]
            : []),
          action(tr('Buscar no terminal'), 'find', () => app.searchIn(active)),
          action(tr('Dividir a tela'), 'split', () => app.askSplit()),
          action(tr('Salvar a saída desta sessão'), 'save', () => void app.saveOutput(active.focused)),
          action(tr('Fechar esta sessão'), 'close', () => app.closeSession(active.focused)),
        ]
      : []),
    ...(active?.focused.takesCommands
      ? app.snippets.list.map((snippet) => ({
          name: snippet.name,
          detail: tr('executar snippet'),
          icon: 'snippet' as const,
          run: () => void app.snippets.run(active.focused, snippet),
        }))
      : []),
    ...app.tunnels.list.map((tunnel) => ({
      name: tunnel.details.name,
      detail: tunnel.status.state === 'stopped' ? tr('abrir túnel') : tr('encerrar túnel'),
      icon: 'tunnel' as const,
      run: () => void app.tunnels.toggle(tunnel),
    })),
    action(tr('Novo host'), 'plus', () => app.newHost()),
    action(tr('Importar hosts de ~/.ssh'), 'host', () => void app.importHosts()),
    action(tr('Novo túnel'), 'tunnel', () => void app.tunnels.edit(null)),
    action(tr('Novo snippet'), 'snippet', () => void app.snippets.edit(null)),
    action(tr('Exportar backup'), 'lock', () => void app.exportBackup()),
    action(tr('Gerar chave SSH'), 'key', () => void app.generateKey()),
    ...sections.map(({ view, icon, name }) => ({ name: tr(name), detail: tr('abrir tela'), icon, run: () => app.go(view) })),
  ];
}

export const filterItems = (items: PaletteItem[], query: string) =>
  items.filter(({ name, detail }) => matches(query, `${name} ${detail}`));
