/**
 * Envia o que é digitado sempre na ordem. Cada envio espera o anterior, e o que chega nesse meio
 * tempo segue junto no próximo.
 */
export function createWriteQueue(send: (data: string) => Promise<void>) {
  let waiting = '';
  let sending = false;
  return async (data: string) => {
    waiting += data;
    if (sending) return;
    sending = true;
    try {
      while (waiting) {
        const next = waiting;
        waiting = '';
        await send(next);
      }
    } catch {
      // A sessão acabou; o fim dela é avisado por outro caminho.
      waiting = '';
    } finally {
      sending = false;
    }
  };
}
