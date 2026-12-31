import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { createAutosave, type SaveStatus } from './autosave';

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

function setup(initial: string | null, save = vi.fn((_: string) => Promise.resolve())) {
  const statuses: SaveStatus['state'][] = [];
  return { save, statuses, autosave: createAutosave(initial, save, (s) => statuses.push(s.state)) };
}

test('gravar já diz se algo ficou para trás', async () => {
  const { autosave, save } = setup('a');
  expect(await autosave.flush()).toBe(true);
  save.mockRejectedValueOnce(new Error('disco cheio'));
  autosave.change('ab');
  expect(await autosave.flush()).toBe(false);
  expect(await autosave.flush()).toBe(true);
  expect(save).toHaveBeenLastCalledWith('ab');
});

test('junta a digitação em uma gravação e confirma', async () => {
  const { autosave, save, statuses } = setup('a');
  autosave.change('ab');
  autosave.change('abc');
  await vi.runAllTimersAsync();
  expect(save).toHaveBeenCalledExactlyOnceWith('abc');
  expect(statuses).toEqual(['saving', 'saved']);
});

test('não grava o que não mudou', async () => {
  const { autosave, save } = setup('a');
  autosave.change('ab');
  autosave.change('a');
  await autosave.flush();
  expect(save).not.toHaveBeenCalled();
});

test('uma gravação lenta não vence a mais nova', async () => {
  const order: string[] = [];
  const save = vi.fn(async (value: string) => {
    await new Promise((done) => setTimeout(done, value === 'lenta' ? 1000 : 1));
    order.push(value);
  });
  const { autosave } = setup('a', save);
  autosave.change('lenta');
  void autosave.flush();
  await vi.advanceTimersByTimeAsync(10);
  autosave.change('nova');
  void autosave.flush();
  await vi.runAllTimersAsync();
  expect(order).toEqual(['lenta', 'nova']);
});

test('desfaz passo a passo até o começo', async () => {
  const { autosave, save } = setup('a');
  for (const value of ['b', 'c']) {
    autosave.change(value);
    await autosave.flush();
  }
  expect(await autosave.undo()).toBe('b');
  expect(await autosave.undo()).toBe('a');
  expect(autosave.canUndo()).toBe(false);
  expect(await autosave.undo()).toBeNull();
  expect(save.mock.calls.flat()).toEqual(['b', 'c', 'b', 'a']);
});

test('criar algo novo não é desfeito pela edição', async () => {
  const { autosave } = setup(null);
  autosave.change('novo');
  await autosave.flush();
  expect(autosave.canUndo()).toBe(false);
});

test('uma falha é avisada e tentada de novo', async () => {
  const save = vi.fn((_: string) => Promise.resolve()).mockRejectedValueOnce('disco cheio');
  const { autosave, statuses } = setup('a', save);
  autosave.change('b');
  await autosave.flush();
  expect(statuses.at(-1)).toBe('failed');
  await autosave.flush();
  expect(statuses.at(-1)).toBe('saved');
  expect(save).toHaveBeenCalledTimes(2);
});
