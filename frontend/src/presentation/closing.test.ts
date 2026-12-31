import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { Gateways } from '../application/gateways';
import { appWith } from './app-fake';

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

/** O aplicativo aberto, e o pedido do sistema para fechar a janela. */
async function setup(save = vi.fn(async (_: string) => {})) {
  let closing = async () => true;
  const app = appWith({
    settings: { load: async () => null, save } as unknown as Gateways['settings'],
    system: {
      listen: async (events: { closing: () => Promise<boolean> }) => void (closing = events.closing),
      language: async () => 'pt-BR',
      setWindowTheme: async () => {},
    } as unknown as Gateways['system'],
  });
  await app.start();
  app.toast = null;
  return { app, save, close: () => closing() };
}

const question = (app: ReturnType<typeof appWith>) => (app.dialogs[0]?.data as { text: string } | undefined)?.text;

test('fechar logo depois de uma alteração ainda a grava', async () => {
  const { app, save, close } = await setup();
  app.changeSettings({ language: 'en' });
  expect(save).not.toHaveBeenCalled();
  expect(await close()).toBe(true);
  expect(save).toHaveBeenCalledOnce();
  expect(app.dialogs).toEqual([]);
});

test('se algo não puder ser salvo, pergunta antes de fechar', async () => {
  const { app, close } = await setup();
  const forget = app.beforeClosing(async () => false);
  const closed = close();
  await vi.waitFor(() => expect(question(app)).toBe('Há alterações que não foram salvas.'));
  app.dialogs[0]!.close(null);
  expect(await closed).toBe(false);
  // A tela saiu, e o que era dela não segura mais a janela.
  forget();
  expect(await close()).toBe(true);
});

test('um salvamento que não termina não prende a janela', async () => {
  const { app, close } = await setup();
  app.beforeClosing(() => new Promise(() => {}));
  const closed = close();
  await vi.advanceTimersByTimeAsync(2900);
  expect(app.dialogs).toEqual([]);
  await vi.advanceTimersByTimeAsync(200);
  expect(question(app)).toBe('Há alterações que não foram salvas.');
  app.dialogs[0]!.close(true as never);
  expect(await closed).toBe(true);
});

test('espera a resposta de uma pergunta que o salvamento abriu', async () => {
  const { app, close } = await setup();
  app.beforeClosing(async () => (await app.ask('name', {} as never)) !== null);
  const closed = close();
  await vi.advanceTimersByTimeAsync(20_000);
  expect(app.dialogs).toHaveLength(1);
  app.dialogs[0]!.close('mestra' as never);
  expect(await closed).toBe(true);
});
