import { expect, test } from 'vitest';
import { createWriteQueue } from './write-queue';

test('envia na ordem e junta o que chega durante um envio', async () => {
  const sent: string[] = [];
  let finish = () => {};
  const write = createWriteQueue((data) => {
    sent.push(data);
    return new Promise((resolve) => (finish = resolve));
  });
  void write('a');
  void write('b');
  void write('c');
  expect(sent).toEqual(['a']);
  finish();
  await Promise.resolve();
  await Promise.resolve();
  expect(sent).toEqual(['a', 'bc']);
});

test('uma falha não trava a próxima sessão de escrita', async () => {
  let fail = true;
  const sent: string[] = [];
  const write = createWriteQueue(async (data) => {
    if (fail) throw new Error('encerrada');
    sent.push(data);
  });
  await write('perdido');
  fail = false;
  await write('novo');
  expect(sent).toEqual(['novo']);
});
