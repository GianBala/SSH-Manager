import { expect, test } from 'vitest';
import { shortcut } from './shortcuts';

const press = (key: string, held: Partial<KeyboardEvent> = {}) =>
  shortcut({ key, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, ...held } as KeyboardEvent);

test('reconhece os atalhos, com maiúsculas ou não', () => {
  expect(press('k', { ctrlKey: true })).toBe('palette');
  expect(press('K', { ctrlKey: true })).toBe('palette');
  expect(press('C', { ctrlKey: true, shiftKey: true })).toBe('copy');
  expect(press('+', { ctrlKey: true, shiftKey: true })).toBe('zoomIn');
  expect(press('Tab', { ctrlKey: true, shiftKey: true })).toBe('previousTab');
});

test('deixa passar o que é do terminal', () => {
  for (const key of ['c', 'v', 'd', 'w', 'a', 'z']) expect(press(key, { ctrlKey: true })).toBeNull();
  expect(press('k')).toBeNull();
  expect(press('constructor', { ctrlKey: true })).not.toBe('palette');
  // AltGr chega como Ctrl+Alt e escreve caracteres em teclados como o ABNT2.
  expect(press('k', { ctrlKey: true, altKey: true })).toBeNull();
});
