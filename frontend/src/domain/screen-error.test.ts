import { describe, expect, it } from 'vitest';
import { reportOf } from './screen-error';

const withStack = (error: Error, stack: string) => Object.assign(error, { stack });

describe('o que um erro da tela deixa no registro', () => {
  it('guarda o tipo e o lugar, no Windows e no Linux', () => {
    const message = "Cannot read 'C:\\Users\\ana\\senhas.txt' at 10.0.0.5";
    const windows = withStack(new TypeError(message), `TypeError: ${message}\n    at open (http://tauri.localhost/assets/index-a1_B.js:1:234)\n    at http://tauri.localhost/assets/outro.js:20:5`);
    expect(reportOf(windows)).toBe('TypeError index-a1_B.js:1:234 outro.js:20:5');
    const linux = withStack(new RangeError(message), 'open@tauri://localhost/assets/index-a1_B.js:1:234\n@tauri://localhost/assets/outro.js:20:5');
    expect(reportOf(linux)).toBe('RangeError index-a1_B.js:1:234 outro.js:20:5');
  });

  it('não copia nada do texto, nem o que imita um lugar', () => {
    const message = 'linha\n at /assets/segredo.js:1:2 ana@exemplo.com';
    expect(reportOf(withStack(new Error(message), `Error: ${message}\n    at http://tauri.localhost/assets/index.js:3:4`))).toBe('Error index.js:3:4');
    expect(reportOf(Object.assign(new Error('x'), { name: 'servidor exemplo.com', stack: '' }))).toBe('Error');
    expect(reportOf(withStack(new Error(''), 'Error\n    at http://tauri.localhost/assets/index.js:3:4'))).toBe('Error index.js:3:4');
  });

  it('um texto curto não estraga os lugares', () => {
    for (const message of ['1', '34', 'js', 'index', 'n', '/assets/']) {
      const windows = withStack(new TypeError(message), `TypeError: ${message}\n    at a (http://tauri.localhost/assets/index-a1.js:1:234)\n    at http://tauri.localhost/assets/index-a1.js:20:534`);
      expect(reportOf(windows)).toBe('TypeError index-a1.js:1:234 index-a1.js:20:534');
    }
  });

  it('sem um erro com lugar, usa o que o navegador informou', () => {
    const where = 'http://tauri.localhost/assets/index.js:3:4';
    expect(reportOf(null, where)).toBe('erro sem detalhes index.js:3:4');
    expect(reportOf('senha em 10.0.0.5', where)).toBe('erro sem detalhes index.js:3:4');
    expect(reportOf(withStack(new Error('x'), ''), where)).toBe('Error index.js:3:4');
    expect(reportOf(null, 'http://tauri.localhost/:0:0')).toBe('erro sem detalhes');
  });

  it('de uma recusa do programa, só guarda o código', () => {
    expect(reportOf({ code: 'failed', message: 'sem acesso a /home/ana/notas.txt' })).toBe('comando recusado: failed');
    for (const reason of ['senha em 10.0.0.5', { code: 'ana@exemplo.com' }, null, undefined, 7]) expect(reportOf(reason)).toBe('erro sem detalhes');
  });
});
