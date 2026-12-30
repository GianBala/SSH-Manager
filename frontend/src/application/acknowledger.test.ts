import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { createAcknowledger } from './acknowledger';

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

test('confirma na hora quando o lote enche', () => {
  const send = vi.fn();
  const ack = createAcknowledger(send, 100);
  ack(60);
  expect(send).not.toHaveBeenCalled();
  ack(50);
  expect(send).toHaveBeenCalledExactlyOnceWith(110);
});

test('confirma o resto depois de um intervalo, sem repetir', () => {
  const send = vi.fn();
  const ack = createAcknowledger(send, 100);
  ack(10);
  ack(5);
  vi.runAllTimers();
  expect(send).toHaveBeenCalledExactlyOnceWith(15);
});
