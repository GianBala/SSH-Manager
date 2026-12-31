import { expect, test, vi } from 'vitest';
import type { FileGateway } from '../application/gateways';
import type { Transfer } from '../domain/files';
import type { Host } from '../domain/host';
import { appWith } from './app-fake';
import type { Session } from './session.svelte';

const host: Host = {
  id: 'h',
  details: { name: 'web', group: '', address: 'web', port: 22, user: 'ana', auth: { kind: 'password' }, snippet: null, folder: '' },
  os: null,
  lastConnected: null,
  favorites: [],
};

const transfer = (change: Partial<Transfer> = {}): Transfer => ({
  id: 1, session: 7, direction: 'upload', name: 'fotos', items: 1, folder: '/srv', state: 'running',
  totalBytes: 10, doneBytes: 0, totalFiles: 1, doneFiles: 0, skipped: 0, failedFiles: 0, error: null, ...change,
});

/** Uma sessão aberta e os pedidos de arquivos que o aplicativo faz. */
function setup(files: Partial<FileGateway> = {}) {
  const gateway = {
    conflicts: vi.fn(async () => [] as string[]),
    start: vi.fn(async (_: unknown) => 1),
    retry: vi.fn(async () => 2),
    edit: vi.fn(async () => ({ id: 5, name: 'a.txt', path: '/a.txt', changed: false })),
    sendEdit: vi.fn(async () => true),
    closeEdit: vi.fn(async () => {}),
    ...files,
  };
  const app = appWith({ files: gateway as unknown as FileGateway });
  app.openSession(host);
  const session = app.active!.focused;
  session.remoteId = 7;
  session.become('open');
  return { app, session, gateway };
}

/** Responde à janela aberta, como o usuário faria. `null` é desistir. */
async function answer(app: ReturnType<typeof appWith>, kind: string, value: unknown) {
  await vi.waitFor(() => expect(app.dialogs[0]?.kind).toBe(kind));
  const dialog = app.dialogs[0]!;
  if (value !== null) await dialog.attempt(value as never);
  dialog.close(value as never);
  return dialog;
}

/** Abre um arquivo e avisa que ele foi salvo. */
async function savedEdit({ app, session }: { app: ReturnType<typeof appWith>; session: Session }) {
  const entry = { name: 'a.txt', kind: 'file', link: false, size: 1, modified: null, mode: null, hidden: false } as const;
  await app.work.edit(session, { pathOf: (n: string) => `/${n}` } as never, entry, { name: 'x', path: '/x' } as never);
  app.work.editChanged({ id: 5, name: 'a.txt', path: '/a.txt', changed: true });
}

test('a escolha para nomes repetidos vai no pedido, e desistir não copia nada', async () => {
  const { app, session, gateway } = setup({ conflicts: async () => ['fotos'] });
  let copying = app.work.transfer(session, 'upload', ['/fotos'], '/srv');
  await answer(app, 'conflict', 'keepBoth');
  await copying;
  expect(gateway.start).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ session: 7, onConflict: 'keepBoth' }));

  copying = app.work.transfer(session, 'upload', ['/fotos'], '/srv');
  await answer(app, 'conflict', null);
  await copying;
  expect(gateway.start).toHaveBeenCalledOnce();
});

test('tentar de novo repete a mesma transferência, na conexão atual, sem começar outra', async () => {
  const { app, session, gateway } = setup();
  app.work.transferChanged(transfer({ state: 'failed', error: 'a conexão caiu' }));
  session.remoteId = 8;
  const [failed] = app.work.transfers;
  expect(app.work.canRetry(failed!)).toBe(true);
  await app.work.retry(failed!);
  expect(gateway.retry).toHaveBeenCalledExactlyOnceWith(1, 8);
  expect(gateway.start).not.toHaveBeenCalled();
  expect(app.work.transfers).toEqual([]);
});

test('se não der para repetir, a falha continua à vista', async () => {
  const { app } = setup({ retry: () => Promise.reject({ code: 'other', message: 'a sessão foi encerrada' }) });
  app.work.transferChanged(transfer({ state: 'failed' }));
  await app.work.retry(app.work.transfers[0]!);
  expect(app.work.transfers).toHaveLength(1);
  expect(app.toast?.message).toBe('A sessão foi encerrada');
});

test('só envia por cima da mudança de outra pessoa se o usuário confirmar', async () => {
  const sendEdit = vi.fn(async (_id: number, _session: number, overwrite: boolean) => overwrite);
  const context = setup({ sendEdit });
  const { app } = context;
  await savedEdit(context);
  let sending = app.work.sendEdit(app.work.edits[0]!);
  await answer(app, 'confirm', null);
  await sending;
  expect(sendEdit.mock.calls.map((c) => c[2])).toEqual([false]);
  expect(app.work.edits[0]!.sending).toBe(false);

  sending = app.work.sendEdit(app.work.edits[0]!);
  await answer(app, 'confirm', true);
  await sending;
  expect(sendEdit.mock.calls.map((c) => c[2])).toEqual([false, false, true]);
});

test('fechar pergunta se há algo a perder, e desistir mantém tudo', async () => {
  const context = setup();
  const { app, session, gateway } = context;
  app.work.transferChanged(transfer());
  await savedEdit(context);
  let closing = app.closeSession(session);
  const dialog = await answer(app, 'confirm', null);
  await closing;
  expect((dialog.data as { text: string }).text).toMatch(/transferência em andamento.*a\.txt/);
  expect(app.sessions).toEqual([session]);
  expect(gateway.closeEdit).not.toHaveBeenCalled();

  closing = app.closeSession(session);
  await answer(app, 'confirm', true);
  await closing;
  expect(app.sessions).toEqual([]);
  expect(gateway.closeEdit).toHaveBeenCalledExactlyOnceWith(5);
});

test('sem nada pendente, fecha sem perguntar', async () => {
  const { app, session } = setup();
  await app.closeSession(session);
  expect(app.dialogs).toEqual([]);
  expect(app.sessions).toEqual([]);
});
