import { expect, test, vi } from 'vitest';
import type { Gateways } from '../application/gateways';
import type { SshKey } from '../domain/key';
import { appWith } from './app-fake';

const key = { name: 'trabalho', kind: 'Ed25519', encrypted: false, fingerprint: null, publicLine: null, created: null } as SshKey;

const setup = (citedBy: () => Promise<string[]>) => {
  const remove = vi.fn(async () => {});
  return { remove, app: appWith({ keys: { citedBy, delete: remove } as unknown as Gateways['keys'] }) };
};

test('excluir uma chave citada no config do ssh avisa quem a usa', async () => {
  const { app, remove } = setup(async () => ['web', 'Match user git']);
  const deleting = app.deleteKey(key, []);
  await vi.waitFor(() => expect(app.dialogs).toHaveLength(1));
  expect((app.dialogs[0]!.data as { text: string }).text).toContain('cita esta chave em: web, Match user git.');
  app.dialogs[0]!.close(null);
  await deleting;
  expect(remove).not.toHaveBeenCalled();
});

test('sem ler o config, renomear continua possível', async () => {
  const { app } = setup(() => Promise.reject(new Error('sem acesso')));
  const renaming = app.renameKey(key);
  await vi.waitFor(() => expect(app.dialogs[0]?.data).toEqual({ name: 'trabalho', cited: [] }));
  app.dialogs[0]!.close(null);
  await renaming;
});
