import { render } from 'svelte/server';
import { expect, test } from 'vitest';
import type { Question } from '../../domain/question';
import QuestionDialog from './QuestionDialog.svelte';

const shown = (data: Question) =>
  render(QuestionDialog, { props: { data, busy: false, failure: null, error: null, onsubmit() {}, oncancel() {} } }).body;

const challenge = (more: Partial<Extract<Question, { kind: 'challenge' }>>) =>
  shown({ kind: 'challenge', host: 'web', title: '', instructions: '', prompts: [], ...more });

/** O que está dentro da área que diz de quem é a mensagem. */
const said = (html: string) => /<figure[^>]*>([\s\S]*)<\/figure>/.exec(html)?.[1] ?? '';

test('a pergunta do servidor é sempre mostrada como mensagem dele', () => {
  const html = challenge({ prompts: [{ text: 'SSH Manager\nDigite a senha mestra: ', visible: false }] });
  expect(html).toContain('web pede uma confirmação');
  expect(said(html)).toContain('Mensagem do servidor');
  expect(said(html)).toContain('SSH Manager\nDigite a senha mestra: ');
  expect(html.replace(said(html), '')).not.toContain('senha mestra');
});

test('título, instruções e todas as perguntas ficam na mesma área, cada uma com o campo dela', () => {
  const html = said(
    challenge({
      title: 'Duas etapas',
      instructions: 'Escolha uma opção',
      prompts: [{ text: 'Opção: ', visible: true }, { text: 'PIN: ', visible: false }],
    }),
  );
  for (const text of ['Duas etapas', 'Escolha uma opção', 'Opção: ', 'PIN: ']) expect(html).toContain(text);
  expect(html.match(/<input type="(text|password)"/g)).toEqual(['<input type="text"', '<input type="password"']);
});

test('uma pergunta do aplicativo não se diz do servidor', () => {
  expect(shown({ kind: 'masterPassword', create: false, retry: false })).not.toContain('Mensagem do servidor');
});
