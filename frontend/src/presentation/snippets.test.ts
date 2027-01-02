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

test('ao conectar, pede os valores a quem está olhando a sessão', async () => {
  const { app, session, written } = setup(host('ubuntu', 's'));
  let connected = app.snippets.connected(session, false);
  (await dialog(app, 'variables')).close(null);
  await connected;
  expect(written).toEqual([]);

  connected = app.snippets.connected(session, false);
  (await dialog(app, 'variables')).close({ arquivo: 'a' } as never);
  await connected;
  expect(written).toEqual(['tail a', '\r']);
  expect(session.offer).toBeNull();
});

test('ao reconectar, nenhuma janela toma o teclado: a sessão oferece o snippet', async () => {
  for (const [id, automatic] of [['s', true], ['d', true], ['d', false]] as const) {
    const { app, session, written } = setup(host('ubuntu', id));
    session.snippetRan = !automatic;
    await app.snippets.connected(session, automatic);
    expect(app.dialogs).toEqual([]);
    expect(written).toEqual([]);
    expect(session.offer?.id).toBe(id);

    const running = app.snippets.runOffer(session);
    if (id === 's') (await dialog(app, 'variables')).close({ arquivo: 'a' } as never);
    await running;
    expect(written).toEqual([id === 's' ? 'tail a' : 'df -h', '\r']);
    expect(session.offer).toBeNull();
  }
});

test('quedas repetidas deixam uma oferta só, e uma nova queda a retira', async () => {
  const { app, session, written } = setup(host('ubuntu', 'd'));
  await app.snippets.connected(session, false);
  for (let i = 0; i < 5; i++) {
    session.become('reconnecting');
    expect(session.offer).toBeNull();
    session.become('open');
    await app.snippets.connected(session, true);
  }
  expect(app.dialogs).toEqual([]);
  await app.snippets.runOffer(session);
  await app.snippets.runOffer(session);
  expect(written).toEqual(['df -h', '\r', 'df -h', '\r']);
});

test('desistir dos valores mantém a oferta, e executar o snippet à mão a retira', async () => {
  const { app, session } = setup(host('ubuntu', 's'));
  await app.snippets.connected(session, true);
  let running = app.snippets.runOffer(session);
  (await dialog(app, 'variables')).close(null);
  await running;
  expect(session.offer).toBe(logs);

  running = app.snippets.run(session, logs).then(() => {});
  (await dialog(app, 'variables')).close({ arquivo: 'a' } as never);
  await running;
  expect(session.offer).toBeNull();
});

test('com a pessoa em outro lugar, a primeira conexão também não abre uma janela', async () => {
  const away: ((app: ReturnType<typeof appWith>) => void)[] = [
    (app) => app.openSession(host('ubuntu')),
    (app) => app.go('snippets'),
    (app) => (app.palette = 'all' as never),
    (app) => void app.ask('confirm', { title: '', text: '', action: '' }),
  ];
  for (const leave of away) {
    const { app, session, written } = setup(host('ubuntu', 's'));
    leave(app);
    const open = app.dialogs.length;
    await app.snippets.connected(session, false);
    expect(app.dialogs).toHaveLength(open);
    expect(session.offer).toBe(logs);
    expect(written).toEqual([]);
  }
  // Sem valores a pedir, o snippet roda na primeira conexão, como sempre.
  const { app, session, written } = setup(host('ubuntu', 'd'));
  app.go('snippets');
  await app.snippets.connected(session, false);
  expect(written).toEqual(['df -h', '\r']);
});
