import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { waitBefore } from '../domain/reconnection';
import { createReconnection } from './reconnection';

beforeEach(() => void vi.useFakeTimers({ now: 0 }));
afterEach(() => void vi.useRealTimers());

function setup(answers: boolean[] = []) {
  const at: number[] = [];
  const attempt = vi.fn(async () => {
    at.push(Date.now() / 1000);
    return answers.shift() ?? true;
  });
  const on = { waiting: vi.fn(), trying: vi.fn(), gaveUp: vi.fn() };
  return { at, attempt, on, reconnection: createReconnection(attempt, on) };
}

test('espera cada vez mais, e uma hora desiste', async () => {
  const waits = Array.from({ length: 31 }, (_, i) => waitBefore(i));
  expect(waits.slice(0, 7)).toEqual([1000, 2000, 5000, 10_000, 30_000, 60_000, 60_000]);
  expect([waits[29], waits[30]]).toEqual([60_000, null]);

  const { at, on, reconnection } = setup();
  void reconnection.start(0);
  expect(on.waiting).toHaveBeenLastCalledWith(1000);
  await vi.advanceTimersByTimeAsync(3_600_000);
  expect(at.slice(0, 6)).toEqual([1, 3, 8, 18, 48, 108]);
  expect(at).toHaveLength(30);
  expect(on.gaveUp).toHaveBeenCalledOnce();
});

test('para quando a conexão volta, e só recomeça a contagem se ela durar', async () => {
  const { at, reconnection } = setup([true, false, false, false]);
  void reconnection.start(0);
  await vi.advanceTimersByTimeAsync(600_000);
  expect(at).toEqual([1, 3]);
  // Caiu logo em seguida: a espera continua de onde estava.
  void reconnection.start(500);
  await vi.advanceTimersByTimeAsync(600_000);
  expect(at.at(-1)).toBe(605);
  // Agora ela durou.
  void reconnection.start(60_000);
  await vi.advanceTimersByTimeAsync(600_000);
  expect(at.at(-1)).toBe(1201);
});

test('parar vale durante a espera e durante uma tentativa', async () => {
  const { attempt, reconnection } = setup();
  void reconnection.start(0);
  await vi.advanceTimersByTimeAsync(500);
  reconnection.stop();
  await vi.advanceTimersByTimeAsync(600_000);
  expect(attempt).not.toHaveBeenCalled();

  let finish = (_again: boolean) => {};
  attempt.mockImplementation(() => new Promise((resolve) => (finish = resolve)));
  void reconnection.start(0);
  await vi.advanceTimersByTimeAsync(1000);
  expect(attempt).toHaveBeenCalledOnce();
  reconnection.stop();
  finish(true);
  await vi.advanceTimersByTimeAsync(600_000);
  expect(attempt).toHaveBeenCalledOnce();
});

test('dá para não esperar', async () => {
  const { at, reconnection } = setup([true, true, true, false]);
  void reconnection.start(0);
  await vi.advanceTimersByTimeAsync(10_000);
  reconnection.hurry();
  await vi.advanceTimersByTimeAsync(0);
  expect(at).toEqual([1, 3, 8, 10]);
});
