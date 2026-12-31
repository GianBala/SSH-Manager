import { expect, test, vi } from 'vitest';
import type { Host } from '../domain/host';
import { appWith } from './app-fake';

const host = (os: string | null, snippet: string | null = null): Host => ({
  id: 'h',
  details: { name: 'web', group: '', address: 'web', port: 22, user: 'ana', auth: { kind: 'password' }, snippet, folder: '' },
  os,
  lastConnected: null,
  favorites: [],
});

const logs = { id: 's', name: 'Logs', command: 'tail {{arquivo}}' };
const disk = { id: 'd', name: 'Disco', command: 'df -h' };

function setup(server = host('ubuntu')) {
  const app = appWith({});
  app.hosts = [server];
  app.snippets.list = [logs, disk];
  app.openSession(server);
  const session = app.active!.focused;
  const written: string[] = [];
  session.screen = { paste: (t: string) => void written.push(t), focus: () => {} } as never;
  session.send = (data) => void written.push(data);
  session.become('open');
  return { app, session, written };
}

async function dialog(app: ReturnType<typeof appWith>, kind: string) {
  await vi.waitFor(() => expect(app.dialogs[0]?.kind).toBe(kind));
  return app.dialogs[0]!;
}

test('um comando sem variáveis vai direto', async () => {
  const { app, session, written } = setup();
  await app.snippets.run(session, disk);
  expect(written).toEqual(['df -h', '\r']);
  await app.snippets.paste(session, disk);
  expect(written.slice(2)).toEqual(['df -h']);
});

test('pede os valores, lembra os últimos e não envia nada se o usuário desistir', async () => {
  const { app, session, written } = setup();
  let running = app.snippets.run(session, logs);
  (await dialog(app, 'variables')).close({ arquivo: 'a b.log' } as never);
  await running;
  expect(written).toEqual(["tail 'a b.log'", '\r']);

  running = app.snippets.run(session, logs);
  const again = await dialog(app, 'variables');
  expect(again.data).toMatchObject({ title: 'Logs em web', values: { arquivo: 'a b.log' }, shell: 'posix' });
  again.close(null);
  await running;
  expect(written).toHaveLength(2);
});

test('no Windows não põe aspas', async () => {
  const { app, session, written } = setup(host('windows'));
  const pasting = app.snippets.paste(session, logs);
  (await dialog(app, 'variables')).close({ arquivo: 'a b.log' } as never);
  await pasting;
  expect(written).toEqual(['tail a b.log']);
});

test('se a sessão cair enquanto se preenche, nada é enviado', async () => {
  const { app, session, written } = setup();
  const running = app.snippets.run(session, logs);
  const open = await dialog(app, 'variables');
  session.become('reconnecting');
  open.close({ arquivo: 'a' } as never);
  await running;
  expect(written).toEqual([]);
  expect(app.toast?.message).toBe('A sessão não está conectada');
});

test('ao conectar, pede os valores, e ao reconectar pergunta uma vez só', async () => {
  const { app, session, written } = setup(host('ubuntu', 's'));
  let connected = app.snippets.connected(session);
  (await dialog(app, 'variables')).close(null);
  await connected;
  expect(written).toEqual([]);

  for (const value of ['a', 'b']) {
    connected = app.snippets.connected(session);
    (await dialog(app, 'variables')).close({ arquivo: value } as never);
    await connected;
    expect(app.dialogs).toEqual([]);
  }
  expect(written).toEqual(['tail a', '\r', 'tail b', '\r']);

  app.hosts = [host('ubuntu', 'd')];
  connected = app.snippets.connected(session);
  (await dialog(app, 'confirm')).close(null);
  await connected;
  expect(written).toHaveLength(4);
});
