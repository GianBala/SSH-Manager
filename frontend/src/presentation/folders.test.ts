import { expect, test, vi } from 'vitest';
import type { FileGateway, HostGateway } from '../application/gateways';
import type { Listing } from '../domain/files';
import type { Host } from '../domain/host';
import { appWith } from './app-fake';

const listing = (path: string): Listing => ({ path, parent: '/', entries: [] });

const host = (folder: string, favorites: string[] = []): Host => ({
  id: 'h',
  details: { name: 'web', group: '', address: 'web', port: 22, user: 'ana', auth: { kind: 'password' }, snippet: null, folder },
  os: null,
  lastConnected: null,
  favorites,
});

function setup(saved: Host, missing = false) {
  const files = {
    list: vi.fn(async (_: number | null, path: string | null) => listing(path ?? '/casa')),
    startIn: vi.fn(async (_: number, folder: string) => ({ listing: listing(missing ? '/casa' : folder), fallback: missing })),
  };
  let hosts = [saved];
  const setFavorite = vi.fn(async (_: string, folder: string, on: boolean) => {
    hosts = [{ ...saved, favorites: on ? [...hosts[0]!.favorites, folder] : hosts[0]!.favorites.filter((f) => f !== folder) }];
  });
  const app = appWith({
    files: files as unknown as FileGateway,
    hosts: { setFavorite, list: async () => hosts } as unknown as HostGateway,
  });
  app.hosts = hosts;
  app.openSession(saved);
  const session = app.active!.focused;
  session.remoteId = 7;
  session.become('open');
  app.showFiles(session);
  return { app, session, files, setFavorite };
}

test('os arquivos abrem na pasta inicial, e atualizar não volta para ela', async () => {
  const { session, files, app } = setup(host('/srv/site'));
  const { right, left } = session.panes!;
  await vi.waitFor(() => expect(right.path).toBe('/srv/site'));
  expect(files.startIn).toHaveBeenCalledExactlyOnceWith(7, '/srv/site');
  expect(left.path).toBe('/casa');
  await right.go('/etc');
  await right.refresh();
  expect(right.path).toBe('/etc');
  // O caminho apagado leva à pasta pessoal, e não à inicial.
  await right.go(null);
  expect(right.path).toBe('/casa');
  expect(app.toast).toBeNull();
});

test('sem pasta inicial nada muda, e a que não existe mais é avisada', async () => {
  const plain = setup(host(''));
  await vi.waitFor(() => expect(plain.session.panes!.right.path).toBe('/casa'));
  expect(plain.files.startIn).not.toHaveBeenCalled();

  const { app, session } = setup(host('/antiga'), true);
  await vi.waitFor(() => expect(app.toast?.message).toBe('A pasta inicial /antiga não pôde ser aberta. Esta é a pessoal.'));
  expect(session.panes!.right.path).toBe('/casa');
});

test('marca e desmarca favoritas só no servidor', async () => {
  const { app, session, setFavorite } = setup(host('', ['/etc']));
  const { right, left } = session.panes!;
  expect(app.work.favorites(left)).toBeNull();
  await app.work.setFavorite(right, '/srv', true);
  expect(setFavorite).toHaveBeenCalledWith('h', '/srv', true);
  expect(app.work.favorites(right)).toEqual(['/etc', '/srv']);
  await app.work.setFavorite(right, '/etc', false);
  expect(app.work.favorites(right)).toEqual(['/srv']);
});
