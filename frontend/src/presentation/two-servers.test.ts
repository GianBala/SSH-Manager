import { expect, test, vi } from 'vitest';
import type { FileGateway } from '../application/gateways';
import type { Transfer } from '../domain/files';
import type { Host } from '../domain/host';
import { appWith } from './app-fake';

const host = (id: string): Host => ({
  id,
  details: { name: id, group: '', address: id, port: 22, user: 'ana', auth: { kind: 'password' }, snippet: null, folder: '' },
  os: null,
  lastConnected: null,
  favorites: [],
});

/** Uma sessão no servidor `web`, com os arquivos à vista. Os outros abrem com o número 20 em diante. */
function setup(files: Partial<FileGateway> = {}) {
  let next = 20;
  const gateway = {
    open: vi.fn(async (_: string) => next++),
    close: vi.fn(async (_: number) => {}),
    list: vi.fn(async (session: number | null, path: string | null) => ({ path: path ?? `/casa${session ?? ''}`, parent: '/', entries: [] })),
    conflicts: vi.fn(async () => []),
    start: vi.fn(async (_: unknown) => 1),
    retry: vi.fn(async () => 2),
    ...(files as object),
  };
  const app = appWith({ files: gateway as unknown as FileGateway });
  app.hosts = [host('web'), host('banco'), host('outro')];
  app.openSession(app.hosts[0]!);
  const session = app.active!.focused;
  session.remoteId = 7;
  session.become('open');
  app.showFiles(session);
  return { app, session, gateway, left: session.panes!.left, right: session.panes!.right };
}

const transfer = (change: Partial<Transfer>): Transfer => ({
  id: 1, from: 20, to: 7, name: 'site', items: 1, folder: '/srv', state: 'running',
  totalBytes: 10, doneBytes: 0, totalFiles: 1, doneFiles: 0, skipped: 0, failedFiles: 0, error: null, ...change,
});

test('abre outro servidor ao lado, copia dele e volta a este computador', async () => {
  const { app, session, gateway, left, right } = setup();
  await vi.waitFor(() => expect(right.path).toBe('/casa7'));
  await app.work.showLeft(session, app.hosts[1]!);
  expect(gateway.open).toHaveBeenCalledExactlyOnceWith('banco');
  expect([left.path, left.session?.title, left.session?.phase]).toEqual(['/casa20', 'banco', 'open']);
  expect(app.guests).toEqual([left.session]);

  await app.work.copy(session, left, undefined, ['site']);
  expect(gateway.start).toHaveBeenCalledExactlyOnceWith({ from: 20, to: 7, sources: ['/casa20/site'], folder: '/casa7', onConflict: 'replace' });

  await app.work.showLeft(session, null);
  expect(gateway.close).toHaveBeenCalledExactlyOnceWith(20);
  expect([left.path, left.remote, app.guests.length]).toEqual(['/casa', false, 0]);
});

test('uma transferência em andamento segura a troca, e fechar a aba encerra o servidor ao lado', async () => {
  const { app, session, gateway, left } = setup();
  await app.work.showLeft(session, app.hosts[1]!);
  app.work.transferChanged(transfer({}));
  expect(app.work.transfers[0]!.owner).toBe(session);

  const changing = app.work.showLeft(session, app.hosts[2]!);
  await vi.waitFor(() => expect(app.dialogs[0]?.kind).toBe('confirm'));
  app.dialogs[0]!.close(null);
  await changing;
  expect(left.session?.title).toBe('banco');

  app.work.transferChanged(transfer({ state: 'done' }));
  await app.closeSession(session);
  expect(app.sessions).toEqual([]);
  expect(gateway.close).toHaveBeenCalledExactlyOnceWith(20);
});

test('quem escolhe outro enquanto um conecta fica com o último', async () => {
  const waiting: ((id: number) => void)[] = [];
  const { app, session, gateway, left } = setup({ open: vi.fn(() => new Promise<number>((resolve) => void waiting.push(resolve))) });
  const first = app.work.showLeft(session, app.hosts[1]!);
  const second = app.work.showLeft(session, app.hosts[2]!);
  await vi.waitFor(() => expect(waiting).toHaveLength(2));
  waiting[1]!(31);
  waiting[0]!(30);
  await Promise.all([first, second]);
  expect([left.session?.title, left.path]).toEqual(['outro', '/casa31']);
  expect(gateway.close).toHaveBeenCalledExactlyOnceWith(30);
});

test('se não conectar, explica e deixa tentar de novo; se o usuário desistir, volta a este computador', async () => {
  const open = vi.fn<(host: string) => Promise<number>>().mockRejectedValueOnce({ code: 'failed', message: 'o servidor demorou demais para responder' });
  open.mockResolvedValueOnce(40).mockRejectedValueOnce({ code: 'cancelled' });
  const { app, session, left } = setup({ open });
  await app.work.showLeft(session, app.hosts[1]!);
  expect([left.error, left.session?.phase, left.loading]).toEqual(['O servidor demorou demais para responder', 'failed', false]);
  await app.work.again(left);
  expect([left.error, left.path]).toEqual([null, '/casa40']);
  await app.work.showLeft(session, app.hosts[2]!);
  expect([left.remote, left.path]).toEqual([false, '/casa']);
});

test('depois de uma queda, tentar de novo refaz a conexão do lado; uma pasta sem permissão, não', async () => {
  const context = setup();
  const { app, session, gateway, left } = context;
  await app.work.showLeft(session, app.hosts[1]!);
  gateway.list.mockRejectedValueOnce({ code: 'failed', message: '“x”: sem permissão' });
  await left.go('/x');
  await app.work.again(left);
  expect(gateway.open).toHaveBeenCalledOnce();

  gateway.list.mockRejectedValueOnce({ code: 'unavailable', message: 'para entrar de novo, é preciso digitar a senha ou o código' });
  await left.refresh();
  expect(left.disconnected).toBe(true);
  await app.work.again(left);
  expect(gateway.close).toHaveBeenCalledExactlyOnceWith(20);
  expect([left.path, left.error]).toEqual(['/casa20', null]);
  expect(gateway.list).toHaveBeenLastCalledWith(21, '/casa20');
});

test('uma cópia entre servidores só se repete com os dois conectados', async () => {
  const { app, session, gateway, left } = setup();
  await app.work.showLeft(session, app.hosts[1]!);
  app.work.transferChanged(transfer({ state: 'failed' }));
  await app.work.showLeft(session, null);
  expect(app.work.canRetry(app.work.transfers[0]!)).toBe(false);
  await app.work.retry(app.work.transfers[0]!);
  expect(gateway.retry).not.toHaveBeenCalled();
  expect(left.remote).toBe(false);
});

test('sem conexão, o lado do servidor não mostra este computador', async () => {
  const { session, gateway, right } = setup();
  await vi.waitFor(() => expect(right.loaded).toBe(true));
  gateway.list.mockClear();
  session.remoteId = null;
  await right.refresh();
  expect(gateway.list).not.toHaveBeenCalled();
  expect(right.error).toBe('A sessão foi encerrada');
});
