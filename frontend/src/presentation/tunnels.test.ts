import { expect, test, vi } from 'vitest';
import type { TunnelGateway } from '../application/gateways';
import type { Host } from '../domain/host';
import type { Tunnel, TunnelDetails, TunnelStatus } from '../domain/tunnel';
import { appWith } from './app-fake';

const host = { id: 'h', details: { name: 'Produção', address: 'a', user: 'u' } } as Host;
const reverse: TunnelDetails = { name: 'Site', localPort: 3000, host: 'h', way: 'reverse', serverPort: 8080 };
const stopped: TunnelStatus = { id: 't', state: 'stopped', since: null, error: null, reach: null, links: 0 };

async function scene(details: TunnelDetails, acknowledged = false) {
  let tunnel: Tunnel = { id: 't', details, acknowledged, status: stopped };
  const gateway = {
    list: async () => [tunnel],
    acknowledge: vi.fn(async () => void (tunnel = { ...tunnel, acknowledged: true })),
    start: vi.fn(async (_id: string, _allowNetwork: boolean) => {}),
  };
  const app = appWith({ tunnels: gateway as unknown as TunnelGateway });
  app.hosts = [host];
  await app.tunnels.refresh();
  /** Responde à janela aberta. */
  const answer = async (accept: boolean) => {
    await vi.waitFor(() => expect(app.dialogs).toHaveLength(1));
    const dialog = app.dialogs[0]!;
    if (accept) await dialog.attempt(true);
    dialog.close(accept || null);
    return dialog.kind;
  };
  const toggle = () => app.tunnels.toggle(app.tunnels.list[0]!);
  return { app, gateway, answer, toggle };
}

test('um túnel comum liga sem perguntas', async () => {
  const { app, gateway, toggle } = await scene({ name: 'Banco', localPort: 5433, host: 'h', way: 'local', destination: 'localhost:5432' });
  await toggle();
  expect(gateway.start.mock.calls).toEqual([['t', false]]);
  expect(app.toast?.message).toBe('Banco aberto em localhost:5433');
  app.tunnels.changed({ ...stopped, state: 'open', since: 1 });
  expect(app.tunnels.reachedFrom).toEqual([]);
});

test('o reverso avisa só na primeira vez', async () => {
  const { app, gateway, answer, toggle } = await scene(reverse);
  const first = toggle();
  expect(await answer(false)).toBe('reverse');
  await first;
  expect(gateway.start).not.toHaveBeenCalled();
  expect(gateway.acknowledge).not.toHaveBeenCalled();

  const second = toggle();
  await answer(true);
  await second;
  await toggle();
  expect(gateway.acknowledge).toHaveBeenCalledTimes(1);
  expect(gateway.start.mock.calls).toEqual([['t', false], ['t', false]]);
  expect(app.toast?.message).toBe('Site aberto: localhost:8080 no servidor chega a este computador');
});

test('uma porta aberta para a rede só liga com confirmação', async () => {
  const { app, gateway, answer, toggle } = await scene(reverse, true);
  gateway.start.mockImplementation(async (_, allowNetwork) => {
    if (!allowNetwork) throw { code: 'exposed' };
  });
  const refused = toggle();
  expect(await answer(false)).toBe('confirm');
  await refused;
  expect(gateway.start.mock.calls).toEqual([['t', false]]);
  expect(app.toast).toBeNull();

  const accepted = toggle();
  await answer(true);
  await accepted;
  expect(gateway.start.mock.calls.slice(1)).toEqual([['t', false], ['t', true]]);
});

test('Este computador sabe quem o alcança enquanto o túnel está ligado', async () => {
  const { app } = await scene(reverse, true);
  const seen = (state: TunnelStatus['state']) => {
    app.tunnels.changed({ ...stopped, state });
    return app.tunnels.reachedFrom;
  };
  expect([seen('starting'), seen('open'), seen('reconnecting'), seen('stopped')]).toEqual([[], ['h'], ['h'], []]);
});
