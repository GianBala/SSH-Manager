import { expect, test, vi } from 'vitest';
import { withTrust } from './with-trust';

const presented = { algorithm: 'ssh-ed25519', fingerprint: 'SHA256:x' };

test('confia só depois da confirmação e tenta de novo', async () => {
  const attempt = vi.fn()
    .mockRejectedValueOnce({ code: 'unknownServer', presented })
    .mockResolvedValue('ok');
  const trust = vi.fn().mockResolvedValue(undefined);
  expect(await withTrust(attempt, async () => true, trust)).toBe('ok');
  expect(trust).toHaveBeenCalledExactlyOnceWith('SHA256:x', false);
});

test('identidade trocada pede substituição', async () => {
  const attempt = vi.fn()
    .mockRejectedValueOnce({ code: 'serverChanged', presented, recorded: [] })
    .mockResolvedValue('ok');
  const trust = vi.fn().mockResolvedValue(undefined);
  await withTrust(attempt, async () => true, trust);
  expect(trust).toHaveBeenCalledExactlyOnceWith('SHA256:x', true);
});

test('sem confirmação não confia nem tenta de novo', async () => {
  const attempt = vi.fn().mockRejectedValue({ code: 'unknownServer', presented });
  const trust = vi.fn();
  await expect(withTrust(attempt, async () => false, trust)).rejects.toEqual({ code: 'cancelled' });
  expect(attempt).toHaveBeenCalledOnce();
  expect(trust).not.toHaveBeenCalled();
});

test('outros erros passam direto', async () => {
  const confirm = vi.fn();
  const failure = { code: 'failed', message: 'fora do ar' };
  await expect(withTrust(() => Promise.reject(failure), confirm, vi.fn())).rejects.toEqual(failure);
  expect(confirm).not.toHaveBeenCalled();
});
